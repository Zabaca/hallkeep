//! How much memory the program may have: what its container or its service is given, or else all that the
//! machine has. When it takes more, Linux ends it.

use std::fs;
use std::path::Path;

/// In bytes. None where nothing says it, as on a Mac.
pub fn allowed() -> Option<u64> {
    allowed_below(Path::new("/"))
}

fn allowed_below(root: &Path) -> Option<u64> {
    let read = |file: &Path| fs::read_to_string(root.join(file)).ok();
    let groups = read(Path::new("proc/self/cgroup")).unwrap_or_default();
    let machine = read(Path::new("proc/meminfo"));
    let machine = machine.as_deref().and_then(of_the_machine);
    // A group cannot have more than the one it is in, so the least of them holds. A container sees its own
    // as the outermost, and what is told of others is not there.
    let limits = groups.lines().filter_map(|group| {
        let mut parts = group.splitn(3, ':').skip(1);
        let (kinds, path) = (parts.next()?, parts.next()?);
        let (folder, file) = if kinds.is_empty() {
            ("sys/fs/cgroup", "memory.max")
        } else if kinds.split(',').any(|kind| kind == "memory") {
            ("sys/fs/cgroup/memory", "memory.limit_in_bytes")
        } else {
            return None;
        };
        let path = Path::new(path.trim_start_matches('/'));
        let limits = path.ancestors().filter_map(|group| {
            // Without a limit it says "max", or in the old kind a number that no machine has.
            let limit = read(&Path::new(folder).join(group).join(file))?;
            limit.trim().parse::<u64>().ok()
        });
        limits.min()
    });
    limits.chain(machine).min()
}

fn of_the_machine(told: &str) -> Option<u64> {
    let line = told
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kilobytes.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;
    const MACHINE: (&str, &str) = (
        "proc/meminfo",
        "MemTotal:        8388608 kB\nMemFree:  1024 kB\n",
    );

    fn allowed(files: &[(&str, &str)]) -> Option<u64> {
        let root = tempfile::tempdir().unwrap();
        for (file, text) in files {
            let file = root.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        allowed_below(root.path()).map(|bytes| bytes / MIB)
    }

    #[test]
    fn a_container_may_have_what_it_is_given() {
        let group = ("proc/self/cgroup", "0::/\n");
        let limit = |text| ("sys/fs/cgroup/memory.max", text);
        assert_eq!(allowed(&[MACHINE, group, limit("268435456\n")]), Some(256));
        // Without a limit, with one above what there is, and when it does not say.
        for limit in [
            limit("max\n"),
            limit("17179869184\n"),
            limit(""),
            limit("?"),
        ] {
            assert_eq!(allowed(&[MACHINE, group, limit]), Some(8192));
        }
        assert_eq!(allowed(&[MACHINE, group]), Some(8192));
        assert_eq!(allowed(&[MACHINE]), Some(8192));
    }

    #[test]
    fn a_service_may_have_no_more_than_what_it_is_in() {
        let group = ("proc/self/cgroup", "0::/login.slice/hallkeep.service\n");
        let own = "sys/fs/cgroup/login.slice/hallkeep.service/memory.max";
        let around = "sys/fs/cgroup/login.slice/memory.max";
        for (own_limit, around_limit, least) in [
            ("max", "536870912", 512),
            ("268435456", "max", 256),
            ("268435456", "536870912", 256),
            ("536870912", "268435456", 256),
        ] {
            let files = [MACHINE, group, (own, own_limit), (around, around_limit)];
            assert_eq!(allowed(&files), Some(least));
        }
    }

    #[test]
    fn the_old_kind_of_groups_is_read_too() {
        let group = (
            "proc/self/cgroup",
            "12:cpu,cpuacct:/docker/ab\n4:memory:/docker/ab\n1:name=systemd:/docker/ab\n0::/x\n",
        );
        let own = "sys/fs/cgroup/memory/docker/ab/memory.limit_in_bytes";
        // In a container its own folder is the outermost.
        let inside = "sys/fs/cgroup/memory/memory.limit_in_bytes";
        let none = "9223372036854771712\n";
        let limit = "134217728\n";
        assert_eq!(
            allowed(&[MACHINE, group, (own, limit), (inside, none)]),
            Some(128)
        );
        assert_eq!(allowed(&[MACHINE, group, (inside, limit)]), Some(128));
        assert_eq!(allowed(&[MACHINE, group, (inside, none)]), Some(8192));
    }

    #[test]
    fn where_nothing_is_said_nothing_is_known() {
        assert_eq!(allowed(&[]), None);
        assert_eq!(allowed(&[("proc/meminfo", "MemTotal: many kB\n")]), None);
        assert_eq!(allowed(&[("proc/self/cgroup", "0:\n\n::\nmemory")]), None);
    }
}
