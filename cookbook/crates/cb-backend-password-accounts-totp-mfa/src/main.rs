//! The demo: the vectors, the account service section by section, then the production tips.
//!   Run: cargo run --release -p cb-backend-password-accounts-totp-mfa

use backend_password_accounts_totp_mfa::checks;

#[tokio::main]
async fn main() {
    checks::vectors();
    checks::everyday_core();
    checks::intermediate();
    checks::less_known().await;
    checks::production_tips();
    println!("OK");
}
