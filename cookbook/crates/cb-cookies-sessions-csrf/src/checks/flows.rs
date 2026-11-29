//! Sections 3 to 7: five flows through the real server, with the jar handled by hand (reqwest has no cookie feature
//! here). First visit, login with rotation, the CSRF-protected request, both timeouts, and logout.

use std::sync::atomic::Ordering;

use super::{Story, login_form};
use crate::jar::Ctx;
use crate::transcript::title;

/// 3. Flow 1: the first visit sets an anonymous session and a signed prefs cookie.
pub(crate) async fn first_visit(st: &mut Story) {
    let b = &mut st.b;
    title("flow 1: first visit sets an anonymous session + signed prefs cookie");
    let r = b.call(b.c.get(b.url("/")), Ctx::SameSite).await;
    assert_eq!(r.headers.get_all("set-cookie").iter().count(), 2);
    assert!(r.h("set-cookie").contains("HttpOnly") && r.h("set-cookie").contains("SameSite=Lax"));
    let anon = b.jar.get("sid").unwrap();
    let r = b.call(b.c.get(b.url("/prefs")), Ctx::SameSite).await;
    assert_eq!(r.text(), "prefs ok: theme:dark");
    let r =
        b.c.get(b.url("/prefs"))
            .header("cookie", "prefs=theme:lite.AAAA")
            .send()
            .await
            .unwrap();
    assert_eq!(r.status(), 400, "forged prefs cookie is rejected");
    let r = b.call(b.c.get(b.url("/me")), Ctx::SameSite).await;
    assert_eq!(
        (r.status.as_u16(), r.h("x-session-state")),
        (401, "anonymous".to_string())
    );
    st.anon = anon;
}

/// 4. Flow 2: login rotates the session id (fixation defence).
pub(crate) async fn login_rotates_the_session(st: &mut Story) {
    let b = &mut st.b;
    let anon = st.anon.clone();
    title("flow 2: login rotates the session id (fixation defence)");
    let r = b.call(login_form(b, "wrong"), Ctx::SameSite).await;
    assert_eq!(r.status.as_u16(), 401);
    assert_eq!(
        b.jar.get("sid").unwrap(),
        anon,
        "failed login must not change the session"
    );
    let r = b.call(login_form(b, "s3cret"), Ctx::SameSite).await;
    assert_eq!(r.status.as_u16(), 200);
    let authed = b.jar.get("sid").unwrap();
    assert_ne!(authed, anon, "id rotated on privilege change");
    let attacker =
        b.c.get(b.url("/me"))
            .header("cookie", format!("sid={anon}"))
            .send()
            .await
            .unwrap();
    assert_eq!(
        attacker.status(),
        401,
        "an attacker who planted the old id gains nothing"
    );
}

/// 5. Flow 3: an authenticated request, and a CSRF-protected one.
pub(crate) async fn csrf_protected_request(st: &mut Story) {
    let b = &mut st.b;
    title("flow 3: authenticated request, CSRF-protected request");
    let r = b.call(b.c.get(b.url("/me")), Ctx::SameSite).await;
    assert_eq!(r.text(), "hello ann");
    let token = b.jar.get("csrf").unwrap();
    let r = b.call(b.c.post(b.url("/transfer")), Ctx::SameSite).await;
    assert_eq!(
        r.status.as_u16(),
        403,
        "cookie alone is not enough: no X-CSRF-Token header"
    );
    let r = b
        .call(
            b.c.post(b.url("/transfer"))
                .header("x-csrf-token", "forged-token-value"),
            Ctx::SameSite,
        )
        .await;
    assert_eq!(
        r.status.as_u16(),
        403,
        "attacker cannot read the token, so cannot echo it"
    );
    let r = b
        .call(
            b.c.post(b.url("/transfer")).header("x-csrf-token", &token),
            Ctx::SameSite,
        )
        .await;
    assert_eq!(r.text(), "ann transferred 100");
    // forged cross-site POST: browser applies SameSite=Lax and withholds the cookies entirely
    assert_eq!(
        b.jar
            .header("127.0.0.1", "/transfer", false, Ctx::CrossSiteNavPost),
        None
    );
    let r = b
        .call(b.c.post(b.url("/transfer")), Ctx::CrossSiteNavPost)
        .await;
    assert_eq!(
        r.status.as_u16(),
        401,
        "no cookie sent cross-site: unauthenticated"
    );
}

/// 6. Flow 4: idle and absolute timeouts (server side, injectable clock).
pub(crate) async fn idle_and_absolute_timeouts(st: &mut Story) {
    let b = &mut st.b;
    let clock = &st.clock;
    title("flow 4: idle and absolute timeouts (server-side, injectable clock)");
    clock.fetch_add(1801, Ordering::SeqCst);
    let r = b.call(b.c.get(b.url("/me")), Ctx::SameSite).await;
    assert_eq!(
        (r.status.as_u16(), r.h("x-session-state")),
        (401, "idle-expired".to_string())
    );
    b.call(login_form(b, "s3cret"), Ctx::SameSite).await;
    for _ in 0..2 {
        clock.fetch_add(1500, Ordering::SeqCst);
        assert_eq!(
            b.call(b.c.get(b.url("/me")), Ctx::SameSite)
                .await
                .status
                .as_u16(),
            200
        );
    }
    clock.fetch_add(700, Ordering::SeqCst);
    let r = b.call(b.c.get(b.url("/me")), Ctx::SameSite).await;
    assert_eq!(
        (r.status.as_u16(), r.h("x-session-state")),
        (401, "absolute-expired".to_string())
    );
}

/// 7. Flow 5: logout destroys the session and clears the cookies.
pub(crate) async fn logout(st: &mut Story) {
    let b = &mut st.b;
    title("flow 5: logout destroys the session and clears the cookies");
    b.call(login_form(b, "s3cret"), Ctx::SameSite).await;
    let live = b.jar.get("sid").unwrap();
    let token = b.jar.get("csrf").unwrap();
    let r = b
        .call(
            b.c.post(b.url("/logout")).header("x-csrf-token", &token),
            Ctx::SameSite,
        )
        .await;
    assert!(r.h("set-cookie").contains("Max-Age=0"));
    assert!(
        b.jar.get("sid").is_none() && b.jar.get("csrf").is_none(),
        "jar dropped both cookies"
    );
    assert_eq!(
        b.call(b.c.get(b.url("/me")), Ctx::SameSite)
            .await
            .status
            .as_u16(),
        401
    );
    let replay =
        b.c.get(b.url("/me"))
            .header("cookie", format!("sid={live}"))
            .send()
            .await
            .unwrap();
    assert_eq!(
        replay.status(),
        401,
        "a stolen copy of the old cookie is dead server-side too"
    );
}
