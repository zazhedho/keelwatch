use domain::shared::{FieldError, Language};
use serde::{Deserialize, Serialize, de::IgnoredAny};

#[derive(Deserialize)]
pub(super) struct SettingsRequest {
    #[serde(default)]
    language: LanguageValue,
}

#[derive(Default, Deserialize)]
#[serde(untagged)]
enum LanguageValue {
    Text(String),
    Other(IgnoredAny),
    #[default]
    #[serde(skip)]
    Missing,
}

impl TryFrom<SettingsRequest> for Language {
    type Error = FieldError;

    fn try_from(request: SettingsRequest) -> Result<Self, Self::Error> {
        let invalid = || FieldError::invalid_format("language", "must be en or id");
        match request.language {
            LanguageValue::Text(value) => Self::parse(&value).ok_or_else(invalid),
            LanguageValue::Other(_) => Err(invalid()),
            LanguageValue::Missing => Err(FieldError::required("language")),
        }
    }
}

#[derive(Serialize)]
pub(super) struct SettingsResponse {
    pub(super) language: &'static str,
}
