use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const DATABASE_FILE: &str = "quotadesk.sqlite3";
const PREFERENCES_FILE: &str = "window-state.json";
const EXPECTED_PROFILE: &str = "opensource-dev";

/// Moves the earlier roaming profile into the user's local-data directory without deleting the source.
pub fn migrate_existing_profile(source: &Path, destination: &Path) -> Result<(), String> {
    if source == destination {
        return Ok(());
    }

    let source_database = source.join(DATABASE_FILE);
    let destination_database = destination.join(DATABASE_FILE);
    let source_preferences = source.join(PREFERENCES_FILE);
    let destination_preferences = destination.join(PREFERENCES_FILE);

    if !source_database.is_file() && !source_preferences.is_file() {
        return Ok(());
    }
    fs::create_dir_all(destination).map_err(|error| {
        format!("Não foi possível preparar a pasta local do QuotaDesk: {error}")
    })?;

    if source_database.is_file() && !destination_database.exists() {
        backup_database(&source_database, &destination_database)?;
    }

    if source_preferences.is_file() && !destination_preferences.exists() {
        copy_preferences(&source_preferences, &destination_preferences)?;
    }

    Ok(())
}

/// Refuses to open an existing database unless its marker matches this application edition.
pub fn validate_existing_profile(database_path: &Path) -> Result<(), String> {
    if !database_path.is_file() {
        return Ok(());
    }
    let connection = Connection::open_with_flags(
        database_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| {
        format!("Não foi possível identificar o perfil local do QuotaDesk: {error}")
    })?;
    // The first run was interrupted before creating anything; there is no profile to protect.
    let objects: i64 = connection
        .query_row("SELECT COUNT(*) FROM sqlite_master", [], |row| row.get(0))
        .map_err(|error| format!("O banco local do QuotaDesk não pôde ser lido: {error}"))?;
    if objects == 0 {
        return Ok(());
    }
    let profile = read_profile(&connection)?;
    if profile != EXPECTED_PROFILE {
        return Err(
            "O banco local não pertence a esta edição do QuotaDesk; os dados foram preservados."
                .into(),
        );
    }
    Ok(())
}

fn backup_database(source: &Path, destination: &Path) -> Result<(), String> {
    let source_connection = Connection::open_with_flags(
        source,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("Não foi possível ler o perfil anterior do QuotaDesk: {error}"))?;
    let profile = read_profile(&source_connection)?;
    if profile != EXPECTED_PROFILE {
        return Err("O perfil encontrado não pertence a esta edição do QuotaDesk; os dados foram preservados.".into());
    }

    let temporary = migration_path(destination);
    let result = (|| {
        let mut destination_connection = Connection::open(&temporary).map_err(|error| {
            format!("Não foi possível preparar a cópia local do QuotaDesk: {error}")
        })?;
        {
            let backup =
                Backup::new(&source_connection, &mut destination_connection).map_err(|error| {
                    format!("Não foi possível copiar o perfil do QuotaDesk: {error}")
                })?;
            backup
                .run_to_completion(64, Duration::from_millis(25), None)
                .map_err(|error| format!("A cópia local do perfil do QuotaDesk falhou: {error}"))?;
        }
        drop(destination_connection);
        fs::rename(&temporary, destination).map_err(|error| {
            format!("Não foi possível finalizar a cópia local do QuotaDesk: {error}")
        })
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn read_profile(connection: &Connection) -> Result<String, String> {
    connection
        .query_row(
            "SELECT value FROM app_metadata WHERE key = 'profile'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| format!("O perfil do banco QuotaDesk não pôde ser identificado: {error}"))
}

fn copy_preferences(source: &Path, destination: &Path) -> Result<(), String> {
    let temporary = migration_path(destination);
    let result = fs::copy(source, &temporary)
        .and_then(|_| fs::rename(&temporary, destination))
        .map(|_| ())
        .map_err(|error| {
            format!("Não foi possível copiar as preferências locais do QuotaDesk: {error}")
        });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn migration_path(destination: &Path) -> PathBuf {
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(DATABASE_FILE);
    destination.with_file_name(format!("{file_name}.migrating-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TemporaryDirectories(PathBuf);

    impl TemporaryDirectories {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "quotadesk-profile-migration-{}",
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn source(&self) -> PathBuf {
            self.0.join("roaming")
        }

        fn destination(&self) -> PathBuf {
            self.0.join("local")
        }
    }

    impl Drop for TemporaryDirectories {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_profile(path: &Path, profile: &str, value: &str) {
        fs::create_dir_all(path).unwrap();
        let connection = Connection::open(path.join(DATABASE_FILE)).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE app_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE fixture (value TEXT NOT NULL);",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO app_metadata (key, value) VALUES ('profile', ?1)",
                [profile],
            )
            .unwrap();
        connection
            .execute("INSERT INTO fixture (value) VALUES (?1)", [value])
            .unwrap();
    }

    #[test]
    fn migrates_only_the_matching_profile_and_preserves_the_source() {
        let directories = TemporaryDirectories::new();
        create_profile(&directories.source(), EXPECTED_PROFILE, "provider-config");
        fs::write(
            directories.source().join(PREFERENCES_FILE),
            "{\"compact\":true}",
        )
        .unwrap();

        migrate_existing_profile(&directories.source(), &directories.destination()).unwrap();

        let migrated = Connection::open(directories.destination().join(DATABASE_FILE)).unwrap();
        let value: String = migrated
            .query_row("SELECT value FROM fixture", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "provider-config");
        validate_existing_profile(&directories.destination().join(DATABASE_FILE)).unwrap();
        assert!(directories.source().join(DATABASE_FILE).exists());
        assert_eq!(
            fs::read_to_string(directories.destination().join(PREFERENCES_FILE)).unwrap(),
            "{\"compact\":true}"
        );
    }

    #[test]
    fn refuses_a_database_from_another_profile_without_copying_it() {
        let directories = TemporaryDirectories::new();
        create_profile(&directories.source(), "personal", "private-config");

        assert!(
            migrate_existing_profile(&directories.source(), &directories.destination()).is_err()
        );
        assert!(!directories.destination().join(DATABASE_FILE).exists());
        assert!(directories.source().join(DATABASE_FILE).exists());
    }

    #[test]
    fn existing_local_profile_wins_and_is_never_overwritten() {
        let directories = TemporaryDirectories::new();
        create_profile(&directories.source(), EXPECTED_PROFILE, "old-config");
        create_profile(
            &directories.destination(),
            EXPECTED_PROFILE,
            "current-config",
        );

        migrate_existing_profile(&directories.source(), &directories.destination()).unwrap();

        let local = Connection::open(directories.destination().join(DATABASE_FILE)).unwrap();
        let value: String = local
            .query_row("SELECT value FROM fixture", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "current-config");
    }

    #[test]
    fn a_first_run_interrupted_before_the_schema_can_start_again() {
        let directories = TemporaryDirectories::new();
        fs::create_dir_all(directories.destination()).unwrap();
        let path = directories.destination().join(DATABASE_FILE);
        fs::write(&path, b"").unwrap();
        validate_existing_profile(&path).unwrap();
        // A database with content but without the marker is still someone else's.
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE other (value TEXT);")
            .unwrap();
        assert!(validate_existing_profile(&path).is_err());
    }

    #[test]
    fn rejects_an_existing_local_database_from_another_edition() {
        let directories = TemporaryDirectories::new();
        create_profile(&directories.destination(), "personal", "private-config");

        assert!(validate_existing_profile(&directories.destination().join(DATABASE_FILE)).is_err());

        let local = Connection::open(directories.destination().join(DATABASE_FILE)).unwrap();
        let value: String = local
            .query_row("SELECT value FROM fixture", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "private-config");
    }
}
