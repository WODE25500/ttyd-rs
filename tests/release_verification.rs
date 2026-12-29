use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::json;
use tempfile::TempDir;

const ARCHIVE_NAME: &str = "ttyd-rs-0.2.0-x86_64-test.zip";

fn find_openssl() -> PathBuf {
    if let Some(path) = std::env::var_os("OPENSSL_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return path;
        }
    }

    let probe = Command::new("openssl").arg("version").output();
    if probe.as_ref().is_ok_and(|output| output.status.success()) {
        return PathBuf::from("openssl");
    }

    #[cfg(windows)]
    {
        let program_files = std::env::var_os("ProgramFiles")
            .unwrap_or_else(|| std::ffi::OsString::from(r"C:\Program Files"));
        for relative in [
            r"Git\usr\bin\openssl.exe",
            r"Git\mingw64\bin\openssl.exe",
            r"Git\usr\local\bin\openssl.exe",
        ] {
            let candidate = PathBuf::from(&program_files).join(relative);
            if candidate.is_file() {
                return candidate;
            }
        }
    }

    panic!(
        "OpenSSL is required for release-verifier tests; set OPENSSL_BIN to its executable path"
    );
}

fn run_checked(command: &mut Command) -> Output {
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("failed to launch command: {error}"));
    assert!(
        output.status.success(),
        "command failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn sha256(openssl: &Path, path: &Path) -> String {
    let output = run_checked(
        Command::new(openssl)
            .arg("dgst")
            .arg("-sha256")
            .arg("-r")
            .arg(path),
    );
    let stdout = String::from_utf8(output.stdout).expect("OpenSSL digest output is UTF-8");
    stdout
        .split_once(' ')
        .map(|(digest, _)| digest.to_owned())
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .expect("OpenSSL returned a SHA-256 digest")
}

fn write_release(directory: &Path, openssl: &Path) -> PathBuf {
    fs::create_dir_all(directory).expect("create release directory");
    let archive = directory.join(ARCHIVE_NAME);
    fs::write(&archive, b"deterministic release fixture\n").expect("write release fixture");
    let archive_hash = sha256(openssl, &archive);
    let metadata_name = "ttyd-rs-0.2.0-x86_64-test.release.json";
    let metadata_path = directory.join(metadata_name);
    let metadata = json!({
        "schema": 1,
        "name": "ttyd-rs",
        "version": "0.2.0",
        "target": "x86_64-test",
        "commit": "0123456789abcdef0123456789abcdef01234567",
        "dirty": false,
        "source_date_epoch": 1_800_000_000,
        "archive": ARCHIVE_NAME,
        "archive_sha256": archive_hash,
        "binary_sha256": "a".repeat(64),
        "signing": {
            "signed": true,
            "hook_executed": true
        }
    });
    fs::write(
        &metadata_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&metadata).expect("serialize release metadata")
        ),
    )
    .expect("write release metadata");
    let metadata_hash = sha256(openssl, &metadata_path);
    fs::write(
        directory.join("SHA256SUMS.txt"),
        format!("{archive_hash}  {ARCHIVE_NAME}\n{metadata_hash}  {metadata_name}\n"),
    )
    .expect("write checksum manifest");
    archive
}

fn generate_test_signing_material(
    trust_directory: &Path,
    release_directory: &Path,
    openssl: &Path,
    archive: &Path,
) -> (PathBuf, PathBuf) {
    fs::create_dir_all(trust_directory).expect("create trusted-material directory");
    let private_key = trust_directory.join("test-private.pem");
    let public_key = trust_directory.join("test-public.pem");
    let signature = release_directory.join(format!("{ARCHIVE_NAME}.sig"));

    run_checked(
        Command::new(openssl)
            .args(["genpkey", "-algorithm", "EC"])
            .args(["-pkeyopt", "ec_paramgen_curve:P-256"])
            .arg("-out")
            .arg(&private_key),
    );
    run_checked(
        Command::new(openssl)
            .arg("pkey")
            .arg("-in")
            .arg(&private_key)
            .arg("-pubout")
            .arg("-out")
            .arg(&public_key),
    );
    run_checked(
        Command::new(openssl)
            .arg("dgst")
            .arg("-sha256")
            .arg("-sign")
            .arg(&private_key)
            .arg("-out")
            .arg(&signature)
            .arg(archive),
    );

    (public_key, signature)
}

fn run_verifier(
    release_directory: &Path,
    public_key: &Path,
    verifier: &Path,
    signature: &Path,
) -> Output {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

    #[cfg(windows)]
    {
        let script = repository.join("scripts").join("verify-release.ps1");
        let powershell = if Command::new("pwsh").arg("-Version").output().is_ok() {
            "pwsh"
        } else {
            "powershell.exe"
        };
        Command::new(powershell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .arg("-ReleaseDirectory")
            .arg(release_directory)
            .arg("-ArchiveName")
            .arg(ARCHIVE_NAME)
            .arg("-PublicKey")
            .arg(public_key)
            .arg("-Verifier")
            .arg(verifier)
            .arg("-Signature")
            .arg(signature)
            .output()
            .expect("run PowerShell release verifier")
    }

    #[cfg(not(windows))]
    {
        let script = repository.join("scripts").join("verify-release.sh");
        Command::new("bash")
            .arg(script)
            .arg("--release-directory")
            .arg(release_directory)
            .arg("--archive")
            .arg(ARCHIVE_NAME)
            .arg("--public-key")
            .arg(public_key)
            .arg("--verifier")
            .arg(verifier)
            .arg("--signature")
            .arg(signature)
            .output()
            .expect("run shell release verifier")
    }
}

fn assert_rejected(output: &Output, expected: &str) {
    assert!(
        !output.status.success(),
        "verifier unexpectedly accepted invalid input:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .to_ascii_lowercase();
    assert!(
        combined.contains(expected),
        "verifier error did not mention {expected:?}:\n{combined}"
    );
}

#[test]
fn release_verifier_accepts_signed_package_and_rejects_tampering() {
    let temp = TempDir::new().expect("create temporary directory");
    let openssl = find_openssl();
    let release_directory = temp.path().join("release");
    let trust_directory = temp.path().join("trust");
    let archive = write_release(&release_directory, &openssl);
    let (public_key, signature) =
        generate_test_signing_material(&trust_directory, &release_directory, &openssl, &archive);

    let verified = run_verifier(&release_directory, &public_key, &openssl, &signature);
    assert!(
        verified.status.success(),
        "valid package was rejected:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&verified.stdout),
        String::from_utf8_lossy(&verified.stderr)
    );
    assert!(String::from_utf8_lossy(&verified.stdout).contains("Verified release manifest"));

    let missing_signature = release_directory.join("missing.sig");
    let output = run_verifier(
        &release_directory,
        &public_key,
        &openssl,
        &missing_signature,
    );
    assert_rejected(&output, "signature");

    let missing_key = trust_directory.join("missing-public.pem");
    let output = run_verifier(&release_directory, &missing_key, &openssl, &signature);
    assert_rejected(&output, "public key");

    let missing_verifier = trust_directory.join("missing-openssl");
    let output = run_verifier(
        &release_directory,
        &public_key,
        &missing_verifier,
        &signature,
    );
    assert_rejected(&output, "verifier");

    let untrusted_key = release_directory.join("untrusted-public.pem");
    fs::copy(&public_key, &untrusted_key).expect("copy untrusted test key");
    let output = run_verifier(&release_directory, &untrusted_key, &openssl, &signature);
    assert_rejected(&output, "outside");

    let metadata_path = release_directory.join("ttyd-rs-0.2.0-x86_64-test.release.json");
    let checksums_path = release_directory.join("SHA256SUMS.txt");
    let original_metadata = fs::read_to_string(&metadata_path).expect("read release metadata");
    let original_checksums = fs::read_to_string(&checksums_path).expect("read checksum manifest");
    let mut metadata: serde_json::Value =
        serde_json::from_str(&original_metadata).expect("parse release metadata");
    metadata["archive_sha256"] = json!("0".repeat(64));
    fs::write(
        &metadata_path,
        format!(
            "{}\n",
            serde_json::to_string_pretty(&metadata).expect("serialize modified metadata")
        ),
    )
    .expect("write modified release metadata");
    let archive_hash = sha256(&openssl, &archive);
    let metadata_hash = sha256(&openssl, &metadata_path);
    fs::write(
        &checksums_path,
        format!("{archive_hash}  {ARCHIVE_NAME}\n{metadata_hash}  ttyd-rs-0.2.0-x86_64-test.release.json\n"),
    )
    .expect("write recomputed checksum manifest");
    let output = run_verifier(&release_directory, &public_key, &openssl, &signature);
    assert_rejected(&output, "manifest archive_sha256");
    fs::write(&metadata_path, original_metadata).expect("restore release metadata");
    fs::write(&checksums_path, original_checksums).expect("restore checksum manifest");

    let mut modified = fs::read(&archive).expect("read archive fixture");
    modified.extend_from_slice(b"tampered\n");
    fs::write(&archive, modified).expect("modify archive fixture");
    let output = run_verifier(&release_directory, &public_key, &openssl, &signature);
    assert_rejected(&output, "sha-256");
}
