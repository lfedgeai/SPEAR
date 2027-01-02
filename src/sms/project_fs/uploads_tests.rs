//! Storage error adaptation preserves the existing public upload contract.
//! 存储错误适配保持既有公开上传契约。
use super::{upload_status, UploadError};
use tonic::Code;

#[test]
fn upload_errors_preserve_rpc_codes_and_complete_messages() {
    for (error, code, message) in [
        (
            UploadError::InvalidInput("Invalid upload content type"),
            Code::InvalidArgument,
            "Invalid upload content type",
        ),
        (
            UploadError::TooLarge,
            Code::ResourceExhausted,
            "Upload exceeds complete file limit",
        ),
        (
            UploadError::Unavailable("Cannot sign content upload"),
            Code::Unavailable,
            "Cannot sign content upload",
        ),
        (
            UploadError::Unavailable("Cannot verify uploaded content"),
            Code::Unavailable,
            "Cannot verify uploaded content",
        ),
        (
            UploadError::NotFound,
            Code::NotFound,
            "Uploaded content not found",
        ),
        (
            UploadError::Unverified,
            Code::FailedPrecondition,
            "Storage did not return a verified SHA-256",
        ),
        (
            UploadError::Mismatch,
            Code::Aborted,
            "Uploaded content does not match the frozen specification",
        ),
    ] {
        let status = upload_status(error);
        assert_eq!(status.code(), code);
        assert_eq!(status.message(), message);
    }
}
