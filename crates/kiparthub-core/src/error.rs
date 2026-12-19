use thiserror::Error;

/// Errores de dominio con mensajes orientados al usuario en español.
#[derive(Debug, Error)]
pub enum KiparThubError {
    #[error("{0}")]
    Config(String),
    #[error("{0}")]
    CredentialsMissing(String),
    #[error("{0}")]
    Provider(String),
    #[error("{0}")]
    ProviderUnavailable(String),
    #[error("{message}")]
    Network {
        message: String,
        status: Option<u16>,
        url: Option<String>,
    },
    #[error("{0}")]
    Download(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Project(String),
    #[error("{0}")]
    License(String),
    #[error("{0}")]
    Cancelled(String),
    #[error("{message}")]
    ConfirmationRequired { message: String, status: String },
    #[error("{0}")]
    IndexOutOfRange(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Database(String),
    #[error("{0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, KiparThubError>;

impl KiparThubError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation(message.into())
    }

    pub fn project(message: impl Into<String>) -> Self {
        Self::Project(message.into())
    }

    pub fn provider(message: impl Into<String>) -> Self {
        Self::Provider(message.into())
    }

    pub fn network(message: impl Into<String>, status: Option<u16>, url: Option<String>) -> Self {
        Self::Network {
            message: message.into(),
            status,
            url,
        }
    }

    pub fn cancelled() -> Self {
        Self::Cancelled("Operación cancelada por el usuario.".to_string())
    }

    /// Código de salida estable para la CLI.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::IndexOutOfRange(_) => 2,
            Self::ConfirmationRequired { .. } => 3,
            Self::License(_) => 4,
            _ => 1,
        }
    }

    pub fn status_code(&self) -> Option<u16> {
        match self {
            Self::Network { status, .. } => *status,
            _ => None,
        }
    }
}

impl From<std::io::Error> for KiparThubError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(format!("Error de archivo: {value}"))
    }
}

impl From<rusqlite::Error> for KiparThubError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Database(format!("Error de base de datos: {value}"))
    }
}
