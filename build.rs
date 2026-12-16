// Copyright Materialize, Inc. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License in the LICENSE file at the
// root of this repository, or online at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::env;
use std::fs;
#[cfg(unix)]
use std::io::{stderr, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(unix)]
use std::process::Stdio;
#[cfg(unix)]
use std::str;

struct Metadata {
    host: String,
    target: String,
    build_dir: PathBuf,
    install_dir: PathBuf,
}

impl Metadata {
    #[cfg(unix)]
    fn is_cross_compiling(&self) -> bool {
        self.host != self.target
    }

    #[cfg(unix)]
    fn get_target_env(&self, name: &str) -> Option<String> {
        if self.is_cross_compiling() {
            env::var(format!("{}_{}", name, self.target.replace('-', "_"))).ok()
        } else {
            env::var(name).ok()
        }
    }

    #[cfg(unix)]
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.build_dir);
        for name in &["CC", "AR"] {
            if let Some(value) = self.get_target_env(name) {
                cmd.env(name, value);
            }
        }
        cmd
    }
}

fn run(cmd: &mut Command) {
    let status = cmd
        .status()
        .unwrap_or_else(|err| panic!("failed to run {:?}: {}", cmd, err));
    assert!(status.success(), "{:?} failed with {}", cmd, status);
}

fn validate_prebuilt(prefix: &Path, install_dir: &Path, stamp: &str) {
    assert!(
        prefix.is_absolute(),
        "KRB5_SRC_PREBUILT must be an absolute path"
    );
    assert_ne!(
        prefix, install_dir,
        "use a separate copy of the install directory"
    );
    println!("cargo:rerun-if-changed={}", prefix.display());
    let id = fs::read_to_string(prefix.join(".krb5-src"))
        .expect("KRB5_SRC_PREBUILT must contain a completed krb5-src install");
    assert_eq!(id, stamp, "incompatible KRB5_SRC_PREBUILT");
    for file in [
        "include/krb5.h",
        "include/gssapi/gssapi.h",
        "lib/libgssapi_krb5.a",
        "lib/libkrb5.a",
        "lib/libk5crypto.a",
        "lib/libcom_err.a",
        "lib/libkrb5support.a",
    ] {
        assert!(
            prefix.join(file).is_file(),
            "missing {} in KRB5_SRC_PREBUILT",
            file
        );
    }
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let metadata = Metadata {
        host: env::var("HOST").unwrap(),
        target: env::var("TARGET").unwrap(),
        build_dir: out_dir.join("build"),
        install_dir: out_dir.join("install"),
    };

    // Only local default-feature dev builds may use a developer-supplied install.
    let local_dev = cfg!(unix)
        && metadata.host == metadata.target
        && env::var("PROFILE").as_deref() == Ok("debug")
        && !cfg!(any(
            feature = "nls",
            feature = "binaries",
            feature = "openssl-sys"
        ));
    let stamp = format!(
        "MIT krb5 {} {}",
        include_str!("krb5/VERSION").trim(),
        metadata.target
    );
    if local_dev {
        println!("cargo:rerun-if-env-changed=KRB5_SRC_PREBUILT");
        if let Some(prefix) = env::var_os("KRB5_SRC_PREBUILT") {
            let prefix = PathBuf::from(prefix);
            validate_prebuilt(&prefix, &metadata.install_dir, &stamp);
            println!("cargo:root={}", prefix.display());
            return;
        }
        println!("cargo:rerun-if-changed=krb5/src");
        for name in &[
            "CC",
            "AR",
            "CPPFLAGS",
            "CFLAGS",
            "SDKROOT",
            "MACOSX_DEPLOYMENT_TARGET",
        ] {
            println!("cargo:rerun-if-env-changed={}", name);
        }
    }

    fs::create_dir_all(&metadata.build_dir).expect("failed to create build dir");
    fs::create_dir_all(&metadata.install_dir).expect("failed to create install dir");
    build(&metadata);
    if local_dev {
        fs::write(metadata.install_dir.join(".krb5-src"), stamp).expect("write install identity");
    }

    println!("cargo:root={}", metadata.install_dir.display());
}

#[cfg(unix)]
fn build(metadata: &Metadata) {
    // Configure.

    {
        let mut cppflags = env::var("CPPFLAGS").unwrap_or_default();
        let mut cflags = env::var("CFLAGS").unwrap_or_default();

        // Keep the C dialect used for the bundled Kerberos sources
        // local to this build instead of changing CFLAGS for other crates.
        // Static libraries also need position-independent code.
        cflags += " -std=gnu17 -fPIC";

        // If OpenSSL has been vendored, point libkrb5 at the vendored headers.
        if let Ok(openssl_root) = env::var("DEP_OPENSSL_ROOT") {
            cppflags += &format!(" -I{}", Path::new(&openssl_root).join("include").display());
        }

        let mut configure_args = vec![
            format!("--prefix={}", metadata.install_dir.display()),
            "--enable-static".into(),
            "--disable-shared".into(),
            #[cfg(feature = "nls")]
            "--enable-nls".into(),
            #[cfg(not(feature = "nls"))]
            "--disable-nls".into(),
            format!("CPPFLAGS={}", cppflags),
            format!("CFLAGS={}", cflags),
        ];

        // If we're cross-compiling, let configure know.
        if metadata.is_cross_compiling() {
            configure_args.push(format!("--build={}", metadata.host));
            // `--host` is the target platform in autotools parlance, not the
            // host platform.
            configure_args.push(format!("--host={}", metadata.target));
        }

        let configure_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("krb5/src/configure");
        let configure_output = metadata
            .command(configure_path)
            .args(&configure_args)
            .env_remove("CONFIG_SITE")
            .stdout(Stdio::inherit())
            .output()
            .expect("failed to run configure");
        let _ = stderr().write_all(&configure_output.stderr);
        if !configure_output.status.success() && metadata.is_cross_compiling() {
            if let Ok(s) = str::from_utf8(&configure_output.stderr) {
                let last_error = s.trim_end();
                if last_error.ends_with(
                    "Cannot test for constructor/destructor support when cross compiling",
                ) {
                    eprintln!("set krb5_cv_attr_constructor_destructor={{yes|no}} in the environment to skip this test");
                }
                if last_error.ends_with("Cannot test regcomp when cross compiling") {
                    eprintln!(
                        "set ac_cv_func_regcomp={{yes|no}} in the environment to skip this test"
                    );
                }
                if last_error.ends_with(
                    "Cannot test for printf positional argument support when cross compiling",
                ) {
                    eprintln!("set ac_cv_printf_positional={{yes|no}} in the environment to skip this test");
                }
            }
        }
        assert!(configure_output.status.success(), "configure failed");
    }

    // Make.
    {
        // Use Cargo's jobserver with GNU make. BSD make does not support it.
        let make_flags = if cfg!(any(
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "freebsd",
            target_os = "dragonfly",
        )) {
            Default::default()
        } else {
            env::var_os("CARGO_MAKEFLAGS").unwrap_or_default()
        };

        // Hack our way through building just the libraries, and not any of the
        // utility programs. This avoids a dependency on Yacc.
        run(metadata.command("make").arg("install-mkdirs"));
        for dir in &[
            "util/support",
            "util/et",
            "util/profile",
            "util/verto",
            "include",
            "lib",
            #[cfg(feature = "binaries")]
            "plugins/kdb/db2",
            #[cfg(feature = "binaries")]
            "clients",
        ] {
            for target in &["all", "install"] {
                run(metadata
                    .command("make")
                    .arg(target)
                    .current_dir(metadata.build_dir.join(dir))
                    .env("MAKEFLAGS", &make_flags));
            }
        }
    }
}

#[cfg(windows)]
fn build(metadata: &Metadata) {
    if metadata.host != metadata.target {
        panic!("cross-compilation on a Windows host is not supported");
    }

    // The Windows build system doesn't seem to support out-of-tree builds, so
    // copy the source tree into the build directory since we're not allowed to
    // build in the checkout directly.
    let status = Command::new("robocopy")
        .arg("krb5\\src")
        .arg(&metadata.build_dir)
        .args(["/s", "/e"])
        .status()
        .expect("copying source tree failed");
    // Robocopy uses exit codes 0 through 7 for successful copies.
    if !matches!(status.code(), Some(0..=7)) {
        panic!("copying source tree failed: {}", status);
    }

    for args in [
        &["-f", "Makefile.in", "prep-windows"][..],
        &[],
        &["install"],
    ] {
        run(Command::new("nmake")
            .args(args)
            .current_dir(&metadata.build_dir)
            .env("KRB_INSTALL_DIR", &metadata.install_dir));
    }
}
