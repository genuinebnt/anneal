//! One error type for the whole API. Handlers return `Result<_, ApiError>` and `?` does the rest. Every error
//! becomes the same JSON shape with a stable, machine-readable `code`: clients switch on the code, and the
//! message is for people.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// One error type for the whole API. Handlers return `Result<_, ApiError>`; `?` does the rest.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ApiError {
    #[error("the Idempotency-Key header is required for POST /v1/jobs")]
    MissingKey,
    #[error("request body is not valid JSON for a job: {0}")]
    InvalidJson(String),
    #[error("job specification failed validation")]
    Validation(Vec<String>),
    #[error("this Idempotency-Key was already used for a different job")]
    KeyReuse,
    #[error("job {0} does not exist")]
    NotFound(String),
    #[error("job is already {0} and cannot be cancelled")]
    NotCancellable(&'static str),
    #[error("invalid query parameter: {0}")]
    BadQuery(String),
    #[error("service is shutting down and not accepting new jobs")]
    ShuttingDown,
    #[error("no such route")]
    NoRoute,
    #[error("method not allowed")]
    MethodNotAllowed,
    #[error("cannot read the request body: {1}")]
    BadBody(StatusCode, String),
}

impl ApiError {
    /// (HTTP status, stable code). Clients switch on the code; the message is for humans and may change.
    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            Self::MissingKey => (StatusCode::BAD_REQUEST, "missing_idempotency_key"),
            Self::InvalidJson(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_json"),
            Self::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed"),
            Self::KeyReuse => (StatusCode::CONFLICT, "idempotency_key_reuse"),
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "job_not_found"),
            Self::NotCancellable(_) => (StatusCode::CONFLICT, "not_cancellable"),
            Self::BadQuery(_) => (StatusCode::BAD_REQUEST, "bad_query"),
            Self::ShuttingDown => (StatusCode::SERVICE_UNAVAILABLE, "shutting_down"),
            Self::NoRoute => (StatusCode::NOT_FOUND, "no_route"),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"),
            Self::BadBody(status, _) => (*status, "bad_body"), // 413 when the body is too large
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = self.parts();
        let details = match &self {
            Self::Validation(d) => json!(d),
            _ => json!([]),
        };
        let body =
            json!({"error": {"code": code, "message": self.to_string(), "details": details}});
        (status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[tokio::test]
    async fn every_error_has_one_json_shape_with_a_stable_code() {
        let resp = ApiError::Validation(vec!["a".into(), "b".into()]).into_response();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"]["code"], "validation_failed");
        assert_eq!(v["error"]["details"], json!(["a", "b"]));
        assert_eq!(v["error"]["message"], "job specification failed validation");
    }

    #[test]
    fn a_body_error_keeps_the_status_it_came_with() {
        let too_big = ApiError::BadBody(StatusCode::PAYLOAD_TOO_LARGE, "too big".into());
        assert_eq!(too_big.parts(), (StatusCode::PAYLOAD_TOO_LARGE, "bad_body"));
        assert_eq!(ApiError::KeyReuse.parts().0, StatusCode::CONFLICT);
    }
}
