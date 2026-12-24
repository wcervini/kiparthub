use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_kiparthub")
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn isolated_env(cmd: &mut Command, base: &Path) {
    cmd.env("KIPARTHUB_CONFIG_DIR", base.join("config"));
    cmd.env("KIPARTHUB_CACHE_DIR", base.join("cache"));
    cmd.env("KIPARTHUB_DATA_DIR", base.join("data"));
    cmd.env("KIPARTHUB_DISABLE_KEYRING", "1");
    cmd.env(
        "KIPARTHUB_PROVIDER_KEY",
        "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=",
    );
    for key in [
        "KIPARTHUB_MOUSER_API_KEY",
        "TECNOKEY_MOUSER_API_KEY",
        "MOUSER_API_KEY",
        "MOUSER_APY_KEY",
        "KIPARTHUB_CSE_EMAIL",
        "TECNOKEY_CSE_EMAIL",
        "CSE_EMAIL",
        "KIPARTHUB_CSE_PASSWORD",
        "TECNOKEY_CSE_PASSWORD",
        "CSE_PASSWORD",
    ] {
        cmd.env_remove(key);
    }
}

fn assert_db_contains_encrypted_without_plaintext(db_path: &Path, secret: &str) {
    let bytes = fs::read(db_path).unwrap();
    assert!(
        bytes.windows("enc:v1:".len()).any(|w| w == b"enc:v1:"),
        "la base de datos debe contener secretos cifrados"
    );
    assert!(
        !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
        "el secreto no debe aparecer en texto plano en SQLite"
    );
}

#[test]
fn help_and_version_are_available_in_spanish() {
    let out = Command::new(bin()).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains(env!("CARGO_PKG_VERSION")));
    let help = Command::new(bin()).arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("validate-project"));
    assert!(text.contains("import-file"));
    assert!(text.contains("desktop"));
    let v3d = Command::new(bin())
        .args(["validate-3d", "--help"])
        .output()
        .unwrap();
    assert!(v3d.status.success(), "validate-3d debe existir");
}

#[test]
fn inspect_and_import_file_dry_run_and_actual_import() {
    let tmp = tempfile::tempdir().unwrap();
    let root = workspace_root();
    let zip_path = root.join("examples/fixtures/LIB_DEMO-REG-3V3.zip");
    let project = tmp.path().join("proyecto");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("proyecto.kicad_pro"), "{}").unwrap();

    let mut inspect = Command::new(bin());
    isolated_env(&mut inspect, tmp.path());
    let out = inspect
        .args(["component", "inspect", "--json"])
        .arg(&zip_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["has_symbol"], true);
    assert_eq!(json["has_footprint"], true);
    assert_eq!(json["has_3d_model"], true);
    assert_eq!(json["has_datasheet"], true);
    assert_eq!(json["mpn"], "DEMO-REG-3V3");

    let mut dry = Command::new(bin());
    isolated_env(&mut dry, tmp.path());
    let out = dry
        .args(["import-file", "--json", "--dry-run", "--project"])
        .arg(&project)
        .arg(&zip_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["dry_run"], true);
    assert!(report["created_files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().unwrap_or("").contains("KiparThub.kicad_sym")));
    assert!(!project.join("libraries").exists());

    let mut imp = Command::new(bin());
    isolated_env(&mut imp, tmp.path());
    let out = imp
        .args(["import-file", "--json", "--project"])
        .arg(&project)
        .arg(&zip_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["symbol_imported"], true);
    assert_eq!(report["footprint_imported"], true);
    assert_eq!(report["model_imported"], true);
    assert_eq!(report["datasheet_imported"], true);
    assert!(project
        .join("libraries/symbols/KiparThub.kicad_sym")
        .exists());
    assert!(project
        .join("datasheets/TecnoKey_Demo/DEMO-REG-3V3.pdf")
        .exists());
    assert!(!project.join("AGENTS.md.kiparthub.bak").exists());
    let agents = fs::read_to_string(project.join("AGENTS.md")).unwrap();
    assert!(agents.contains("<!-- KIPARTHUB-PLUGIN:START -->"));
    assert!(agents.contains("Descripción del proyecto"));

    let mut validate = Command::new(bin());
    isolated_env(&mut validate, tmp.path());
    let out = validate
        .args(["validate-project", "--json", "--project"])
        .arg(&project)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let validation: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(validation["ok"], true);

    // Reimportación: no duplica símbolos ni entradas de tabla.
    let mut imp2 = Command::new(bin());
    isolated_env(&mut imp2, tmp.path());
    let out = imp2
        .args(["import-file", "--json", "--project"])
        .arg(&project)
        .arg(&zip_path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let lib = fs::read_to_string(project.join("libraries/symbols/KiparThub.kicad_sym")).unwrap();
    assert_eq!(lib.matches("(symbol \"DEMO-REG-3V3\"").count(), 1);
    let table = fs::read_to_string(project.join("sym-lib-table")).unwrap();
    assert_eq!(table.matches("(name \"kiparthub\")").count(), 1);

    // Historial y biblioteca local consultan SQLite.
    let mut history = Command::new(bin());
    isolated_env(&mut history, tmp.path());
    let out = history.args(["history", "--json"]).output().unwrap();
    assert!(out.status.success());
    let hist: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(hist.as_array().unwrap().len() >= 2);

    let mut components = Command::new(bin());
    isolated_env(&mut components, tmp.path());
    let out = components
        .args(["project", "components", "--json", "--project"])
        .arg(&project)
        .output()
        .unwrap();
    assert!(out.status.success());
    let comps: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(comps.as_array().unwrap().len(), 1);
    assert_eq!(comps[0]["mpn"], "DEMO-REG-3V3");
}

#[test]
fn restricted_license_returns_exit_code_4() {
    let tmp = tempfile::tempdir().unwrap();
    let zip_path = tmp.path().join("restricted.zip");
    {
        let mut writer = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("LICENSE.txt", options).unwrap();
        writer
            .write_all(b"For evaluation only, non-commercial")
            .unwrap();
        writer.start_file("broken.kicad_sym", options).unwrap();
        writer.write_all(b"garbage").unwrap();
        writer.finish().unwrap();
    }
    let project = tmp.path().join("proyecto");
    fs::create_dir_all(&project).unwrap();
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["import-file", "--project"])
        .arg(&project)
        .arg(&zip_path)
        .output()
        .unwrap();
    // Sin recursos válidos el error es de validación (1); si hubiera recursos, seria licencia (4).
    assert_eq!(out.status.code(), Some(1));

    // Añadir un símbolo válido para que el paquete tenga un recurso y falle por licencia.
    let zip2 = tmp.path().join("restricted2.zip");
    let symbol = "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"X\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t)\n)\n";
    {
        let mut writer = zip::ZipWriter::new(File::create(&zip2).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("LICENSE.txt", options).unwrap();
        writer
            .write_all(b"For evaluation only, non-commercial")
            .unwrap();
        writer.start_file("X.kicad_sym", options).unwrap();
        writer.write_all(symbol.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["import-file", "--project"])
        .arg(&project)
        .arg(&zip2)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("licencia"));

    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["import-file", "--confirm", "--project"])
        .arg(&project)
        .arg(&zip2)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn config_and_cache_commands_do_not_expose_key() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["config", "set-key", "--key", "demo-secret-value", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("demo-secret-value"));
    let set_result: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(set_result["source"]
        .as_str()
        .unwrap_or("")
        .contains("base de datos SQLite global"));

    let config_file = tmp.path().join("config/config.json");
    assert!(
        !config_file.exists()
            || !fs::read_to_string(&config_file)
                .unwrap_or_default()
                .contains("demo-secret-value")
    );
    let db_path = tmp.path().join("data/kiparthub.db");
    assert_db_contains_encrypted_without_plaintext(&db_path, "demo-secret-value");

    let mut status = Command::new(bin());
    isolated_env(&mut status, tmp.path());
    let out = status
        .args(["config", "status", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("demo-secret-value"));
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["api_key_configured"], true);
    assert_eq!(
        value["api_key_source"],
        "base de datos SQLite global (cifrada)"
    );

    let mut clear_cache = Command::new(bin());
    isolated_env(&mut clear_cache, tmp.path());
    let out = clear_cache
        .args(["config", "clear-cache", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["ok"], true);
}

#[test]
fn cse_credentials_config_never_exposes_password() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args([
            "config",
            "set-cse",
            "--email",
            "user@example.com",
            "--password",
            "cse-secret-value",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("cse-secret-value"));
    let set_result: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(set_result["source"]
        .as_str()
        .unwrap_or("")
        .contains("base de datos SQLite global"));
    let config_file = tmp.path().join("config/config.json");
    assert!(
        !config_file.exists()
            || !fs::read_to_string(&config_file)
                .unwrap_or_default()
                .contains("cse-secret-value")
    );
    let db_path = tmp.path().join("data/kiparthub.db");
    assert_db_contains_encrypted_without_plaintext(&db_path, "cse-secret-value");

    let mut status = Command::new(bin());
    isolated_env(&mut status, tmp.path());
    let out = status
        .args(["config", "status", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("cse-secret-value"));
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["cse_configured"], true);
    assert_eq!(value["cse_email"], "user@example.com");
    assert_eq!(
        value["cse_credential_source"],
        "base de datos SQLite global (cifrada)"
    );

    let mut clear = Command::new(bin());
    isolated_env(&mut clear, tmp.path());
    let out = clear
        .args(["config", "clear-cse", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut status = Command::new(bin());
    isolated_env(&mut status, tmp.path());
    let out = status
        .args(["config", "status", "--json"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["cse_configured"], false);
}

#[test]
fn legacy_config_credentials_are_migrated_to_sqlite() {
    let tmp = tempfile::tempdir().unwrap();
    let config_dir = tmp.path().join("config");
    fs::create_dir_all(&config_dir).unwrap();
    let legacy_path = config_dir.join("config.json");
    fs::write(
        &legacy_path,
        r#"{"cache_enabled":false,"mouser_api_key":"legacy-mouser-key","cse_email":"legacy@example.com","cse_password":"legacy-cse-pass"}"#,
    )
    .unwrap();
    let mut status = Command::new(bin());
    isolated_env(&mut status, tmp.path());
    let out = status
        .args(["config", "status", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("legacy-mouser-key"));
    assert!(!stdout.contains("legacy-cse-pass"));
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(value["api_key_configured"], true);
    assert_eq!(value["cse_email"], "legacy@example.com");
    assert_eq!(
        value["api_key_source"],
        "base de datos SQLite global (cifrada)"
    );
    assert_eq!(
        value["cse_credential_source"],
        "base de datos SQLite global (cifrada)"
    );
    let cleaned = fs::read_to_string(&legacy_path).unwrap();
    assert!(!cleaned.contains("legacy-mouser-key"));
    assert!(!cleaned.contains("legacy-cse-pass"));
    assert!(cleaned.contains("cache_enabled"));
    let db_path = tmp.path().join("data/kiparthub.db");
    assert_db_contains_encrypted_without_plaintext(&db_path, "legacy-mouser-key");
    assert_db_contains_encrypted_without_plaintext(&db_path, "legacy-cse-pass");
}

#[test]
fn bom_generates_from_schematic_and_writes_csv() {
    let tmp = tempfile::tempdir().unwrap();
    let example = workspace_root().join("examples/proyecto-ejemplo");
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["bom", "--json", "--project"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rows = value["rows"].as_array().unwrap();
    let u1 = rows
        .iter()
        .find(|r| r["references"].as_str().unwrap_or("").contains("U1"))
        .expect("U1 en BOM");
    assert_eq!(u1["quantity"], 1);
    assert_eq!(u1["value"], "DEMO-REG-3V3");
    assert_eq!(u1["manufacturer"], "TecnoKey Demo");
    assert_eq!(u1["mpn"], "DEMO-REG-3V3");

    let output_csv = tmp.path().join("BOM.csv");
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["bom", "--project"])
        .arg(&example)
        .arg("--output")
        .arg(&output_csv)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let csv = fs::read_to_string(&output_csv).unwrap();
    assert!(csv.starts_with(
        "References,Quantity,Value,Footprint,Manufacturer,MPN,Description,Datasheet,Supplier,Unit Price,Currency,Total,Supplier SKU,Supplier Stock,Supplier Status,Supplier Available,Supplier URL\n"
    ));
    assert!(csv.contains("U1,1,DEMO-REG-3V3,tecnokey:DEMO-REG-3V3,TecnoKey Demo,DEMO-REG-3V3"));
}

#[test]
fn project_create_makes_blank_kicad_project_with_local_library() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["project", "create", "--parent"])
        .arg(tmp.path())
        .args(["--name", "Proyecto Nuevo", "--json"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(info["name"], "Proyecto Nuevo");
    assert_eq!(info["is_kicad_project"], true);
    let project = PathBuf::from(info["path"].as_str().unwrap());
    for relative in [
        "Proyecto Nuevo.kicad_pro",
        "Proyecto Nuevo.kicad_sch",
        "Proyecto Nuevo.kicad_pcb",
        "sym-lib-table",
        "fp-lib-table",
        "libraries/symbols/KiparThub.kicad_sym",
        "libraries/footprints/KiparThub.pretty",
        "libraries/3dmodels",
        "datasheets",
        ".kiparthub/manifest.json",
        "AGENTS.md",
    ] {
        assert!(project.join(relative).exists(), "falta {relative}");
    }
    let sym_table = fs::read_to_string(project.join("sym-lib-table")).unwrap();
    assert!(sym_table.contains("(name \"kiparthub\")"));
    assert!(sym_table.contains("${KIPRJMOD}/libraries/symbols/KiparThub.kicad_sym"));

    let mut validate = Command::new(bin());
    isolated_env(&mut validate, tmp.path());
    let out = validate
        .args(["validate-project", "--json", "--project"])
        .arg(&project)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let validation: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(validation["ok"], true);

    // KiCad real (si está instalado) debe leer el esquemático y la placa en blanco.
    if let Ok(version) = Command::new("kicad-cli").arg("--version").output() {
        if version.status.success() {
            let svg_dir = tmp.path().join("svg");
            let sch = Command::new("kicad-cli")
                .args(["sch", "export", "svg", "--output"])
                .arg(&svg_dir)
                .arg(project.join("Proyecto Nuevo.kicad_sch"))
                .output()
                .unwrap();
            assert!(
                sch.status.success(),
                "kicad-cli sch: {}",
                String::from_utf8_lossy(&sch.stderr)
            );
            let stats = tmp.path().join("stats.txt");
            let pcb = Command::new("kicad-cli")
                .args(["pcb", "export", "stats", "--output"])
                .arg(&stats)
                .arg(project.join("Proyecto Nuevo.kicad_pcb"))
                .output()
                .unwrap();
            assert!(
                pcb.status.success(),
                "kicad-cli pcb: {}",
                String::from_utf8_lossy(&pcb.stderr)
            );
        }
    }

    let mut again = Command::new(bin());
    isolated_env(&mut again, tmp.path());
    let out = again
        .args(["project", "create", "--parent"])
        .arg(tmp.path())
        .args(["--name", "Proyecto Nuevo"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Ya existe"));
}

#[test]
fn validate_project_example_works() {
    let tmp = tempfile::tempdir().unwrap();
    let example = workspace_root().join("examples/proyecto-ejemplo");
    let mut cmd = Command::new(bin());
    isolated_env(&mut cmd, tmp.path());
    let out = cmd
        .args(["validate-project", "--json", "--project"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["ok"], true);
}
