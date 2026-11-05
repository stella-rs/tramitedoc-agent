//! DomainError → gRPC Status mapping, shared with tramitedoc-api.

use td_domain::DomainError;
use tonic::Status;

/// Maps domain errors to gRPC status codes.
pub fn to_status(e: DomainError) -> Status {
    let msg = e.to_string();
    match e {
        DomainError::InvalidParams(_) => Status::invalid_argument(msg),
        DomainError::NotFound(_) => Status::not_found(msg),
        DomainError::CanRequired | DomainError::InvalidPin(_) => Status::failed_precondition(msg),
        DomainError::UnsupportedDocument(_) => Status::invalid_argument(msg),
        DomainError::Unavailable(_) => Status::unavailable(msg),
        DomainError::Internal(_) => Status::internal(msg),
        DomainError::Unauthenticated(_) => Status::unauthenticated(msg),
        DomainError::Forbidden(_) => Status::permission_denied(msg),
        DomainError::Conflict(_) => Status::failed_precondition(msg),
    }
}
