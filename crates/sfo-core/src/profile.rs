//! Modul manajemen Profile Organizer dan import/ekspor JSON (T3.11, T6.2, T6.3).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Result, SfoError};
use crate::organizer::OrganizerRules;

/// Profil aturan organizer yang dapat disimpan di SQLite serta diimpor/ekspor ke JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizerProfile {
    pub name: String,
    pub rules: OrganizerRules,
    #[serde(default)]
    pub updated_at: i64,
}

impl OrganizerProfile {
    /// Membuat profil baru dengan validasi nama tidak kosong.
    pub fn new(name: impl Into<String>, rules: OrganizerRules) -> Result<Self> {
        let trimmed = name.into().trim().to_owned();
        validate_profile_name(&trimmed)?;
        Ok(Self {
            name: trimmed,
            rules,
            updated_at: 0,
        })
    }
}

/// Ringkasan profil untuk daftar di UI atau CLI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSummary {
    pub id: i64,
    pub name: String,
    pub updated_at: i64,
}

/// Memvalidasi nama profil agar tidak kosong.
pub(crate) fn validate_profile_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(SfoError::InvalidConfig(
            "nama profile tidak boleh kosong".to_owned(),
        ));
    }
    Ok(())
}

/// Mengekspor satu `OrganizerProfile` menjadi string JSON terformat rapi (T6.3).
pub fn export_profile_json(profile: &OrganizerProfile) -> Result<String> {
    validate_profile_name(&profile.name)?;
    Ok(serde_json::to_string_pretty(profile)?)
}

/// Mengimpor `OrganizerProfile` dari string JSON dan memvalidasi isinya (T6.3).
pub fn import_profile_json(json_str: &str) -> Result<OrganizerProfile> {
    let mut profile: OrganizerProfile = serde_json::from_str(json_str)?;
    profile.name = profile.name.trim().to_owned();
    validate_profile_name(&profile.name)?;
    Ok(profile)
}

/// Menyimpan ekspor profile JSON ke berkas di disk.
pub fn export_profile_to_file(path: &Path, profile: &OrganizerProfile) -> Result<()> {
    let json = export_profile_json(profile)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, json.as_bytes())?;
    Ok(())
}

/// Membaca dan mengimpor `OrganizerProfile` dari berkas JSON di disk.
pub fn import_profile_from_file(path: &Path) -> Result<OrganizerProfile> {
    let raw = fs::read_to_string(path)?;
    import_profile_json(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer::{DateFormat, DateSource};

    #[test]
    fn profile_json_roundtrip_preserves_rules_and_rejects_empty_name() {
        let rules = OrganizerRules::default()
            .with_date_source(DateSource::Created)
            .with_date_format(DateFormat::YearMonthDay)
            .with_custom_template("{category}/{year}/{name}");
        let profile = OrganizerProfile::new("Foto Kamera", rules).unwrap();

        let json = export_profile_json(&profile).unwrap();
        let imported = import_profile_json(&json).unwrap();
        assert_eq!(imported.name, "Foto Kamera");
        assert_eq!(imported.rules, profile.rules);

        let bad = import_profile_json(r#"{"name":"   ","rules":{}}"#);
        assert!(bad.is_err());
    }
}
