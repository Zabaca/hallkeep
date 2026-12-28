//! Servers with their keys, kept in a file that only its owner may read.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::problem::Problem;

#[derive(Clone, Serialize, Deserialize)]
pub struct Profile {
    pub server: String,
    pub key: String,
    #[serde(default)]
    pub allow_http: bool,
}

pub struct Profiles {
    file: Option<PathBuf>,
}

impl Profiles {
    /// Where this person's are: `hallkeep/profiles.json` in the folder for settings.
    pub fn of(variable: &dyn Fn(&str) -> Option<String>) -> Self {
        let folder = |name: &str| {
            let folder = variable(name).map(PathBuf::from);
            folder.filter(|folder| folder.is_absolute())
        };
        let settings = folder("XDG_CONFIG_HOME").or_else(|| Some(folder("HOME")?.join(".config")));
        Self {
            file: settings.map(|settings| settings.join("hallkeep").join("profiles.json")),
        }
    }

    #[cfg(test)]
    pub fn at(file: PathBuf) -> Self {
        Self { file: Some(file) }
    }

    pub fn read(&self) -> Result<BTreeMap<String, Profile>, Problem> {
        let Some(file) = &self.file else {
            return Ok(BTreeMap::new());
        };
        let shown = file.display();
        let unreadable = |why: String, fix: String| {
            Problem::usage(
                "profiles_unreadable",
                format!("The saved profiles in {shown} {why}"),
                fix,
            )
        };
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(error) => {
                return Err(unreadable(
                    format!("could not be read ({}).", error.kind()),
                    "Make the file yours and readable, or give the server and the key with HALLKEEP_SERVER and HALLKEEP_KEY.".to_owned(),
                ));
            }
        };
        if open_to_others(file) {
            return Err(unreadable(
                "can be read by others on this machine, so the keys in it may be known to them."
                    .to_owned(),
                format!(
                    "Close it with: chmod 600 {shown}. If others use this machine, end those keys and make new ones."
                ),
            ));
        }
        serde_json::from_str(&text).map_err(|_| {
            unreadable(
                "are not in the form this version of Hallkeep writes.".to_owned(),
                "Move the file away, and save the profiles again.".to_owned(),
            )
        })
    }

    pub fn save(&self, name: &str, profile: Profile) -> Result<PathBuf, Problem> {
        let _alone = self.alone()?;
        let mut all = self.read()?;
        all.insert(name.to_owned(), profile);
        self.write(&all)
    }

    /// Whether there was one with this name.
    pub fn remove(&self, name: &str) -> Result<bool, Problem> {
        if !self.read()?.contains_key(name) {
            return Ok(false);
        }
        let _alone = self.alone()?;
        let mut all = self.read()?;
        let there = all.remove(name).is_some();
        if there {
            self.write(&all)?;
        }
        Ok(there)
    }

    /// Waits until no other command changes the profiles, and keeps others waiting until what it
    /// gives is dropped. The lock is on a file of its own, since the other is replaced each time.
    fn alone(&self) -> Result<Option<File>, Problem> {
        let mut lock = None;
        self.changing(|file, _| {
            let mut options = File::options();
            let options = options.create(true).append(true);
            let held = options.open(file.with_extension("lock"))?;
            match held.lock() {
                // Some shared folders have no locks. Saving there is still better than not.
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
                done => done?,
            }
            lock = Some(held);
            Ok(())
        })?;
        Ok(lock)
    }

    /// The file changes as a whole or not at all, and nobody else can read it at any moment.
    fn write(&self, all: &BTreeMap<String, Profile>) -> Result<PathBuf, Problem> {
        self.changing(|file, folder| {
            let mut whole = NamedTempFile::new_in(folder)?;
            whole.write_all(format!("{:#}\n", serde_json::to_value(all)?).as_bytes())?;
            whole.as_file().sync_all()?;
            whole.persist(file)?;
            Ok(())
        })
    }

    /// Does something with the file and its folder, which is there by then.
    fn changing(
        &self,
        change: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> Result<PathBuf, Problem> {
        let write = |file: &Path| {
            let folder = file.parent().unwrap_or(Path::new("."));
            make_folder(folder)?;
            change(file, folder)
        };
        let Some(file) = &self.file else {
            return Err(Problem::usage(
                "profiles_unwritable",
                "There is no home folder to save a profile in.",
                "Set HOME or XDG_CONFIG_HOME to a folder of yours, or use HALLKEEP_SERVER and HALLKEEP_KEY without a profile.",
            ));
        };
        write(file).map_err(|error: io::Error| {
            Problem::usage(
                "profiles_unwritable",
                format!("The profile could not be saved in {} ({}).", file.display(), error.kind()),
                "Make sure the folder is yours and the disk has room, or use HALLKEEP_SERVER and HALLKEEP_KEY without a profile.",
            )
        })?;
        Ok(file.clone())
    }
}

#[cfg(unix)]
fn open_to_others(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(file).is_ok_and(|about| about.permissions().mode() & 0o077 != 0)
}

#[cfg(not(unix))]
fn open_to_others(_file: &Path) -> bool {
    false
}

#[cfg(unix)]
pub(crate) fn make_folder(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true).mode(0o700).create(folder)
}

#[cfg(not(unix))]
pub(crate) fn make_folder(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn profile(key: &str) -> Profile {
        Profile {
            server: "https://login.example.com".to_owned(),
            key: key.to_owned(),
            allow_http: false,
        }
    }

    #[test]
    fn saved_keys_are_for_their_owner_only() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings/hallkeep/profiles.json");
        let profiles = Profiles::at(file.clone());
        assert!(profiles.read().unwrap().is_empty());
        assert!(!profiles.remove("default").unwrap());
        profiles.save("default", profile("one")).unwrap();
        profiles.save("other", profile("two")).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(file.parent().unwrap()), 0o700);
        assert!(profiles.remove("other").unwrap());
        assert_eq!(mode(&file), 0o600);
        let keys: Vec<_> = profiles.read().unwrap().into_keys().collect();
        assert_eq!(keys, ["default"]);

        // One that others could read is not used, and nothing in it is shown.
        for open in [0o644, 0o640, 0o604] {
            std::fs::set_permissions(&file, PermissionsExt::from_mode(open)).unwrap();
            let refused = profiles.read().err().unwrap();
            assert_eq!(refused.code(), "profiles_unreadable");
            assert!(refused.to_string().contains("chmod 600"));
            assert!(profiles.save("third", profile("three")).is_err());
        }
        std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
        std::fs::write(&file, "{\"default\": \"hunter2\"}").unwrap();
        let refused = profiles.read().err().unwrap();
        assert!(!refused.to_string().contains("hunter2"));
    }

    #[test]
    fn those_saved_at_once_are_all_kept() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("hallkeep/profiles.json");
        std::thread::scope(|all| {
            for at in 0..20 {
                let profiles = Profiles::at(file.clone());
                all.spawn(move || {
                    profiles.save(&format!("p{at}"), profile("one")).unwrap();
                    if at % 2 == 0 {
                        assert!(profiles.remove(&format!("p{at}")).unwrap());
                    }
                });
            }
        });
        assert_eq!(Profiles::at(file).read().unwrap().len(), 10);
    }

    #[test]
    fn they_are_in_the_folder_for_settings() {
        let at = |set: &[(&str, &str)]| {
            let variable = |name: &str| {
                let found = set.iter().find(|(one, _)| *one == name);
                found.map(|(_, value)| (*value).to_owned())
            };
            let file = Profiles::of(&variable).file;
            file.map(|file| file.to_str().unwrap().to_owned())
        };
        let home = ("HOME", "/home/robin");
        assert_eq!(
            at(&[home]).unwrap(),
            "/home/robin/.config/hallkeep/profiles.json"
        );
        assert_eq!(
            at(&[home, ("XDG_CONFIG_HOME", "/settings")]).unwrap(),
            "/settings/hallkeep/profiles.json"
        );
        // One that is no whole path is as if it were not set.
        assert_eq!(at(&[("HOME", "robin")]), None);
        assert!(Profiles { file: None }.read().unwrap().is_empty());
        assert!(
            Profiles { file: None }
                .save("default", profile("one"))
                .is_err()
        );
    }
}
