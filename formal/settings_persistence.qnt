// Formal state-machine specification of Slowpage's crash-safe atomic settings
// persistence (`apps/macos/src/settings_store.rs`: unique sibling temp file
// via `create_new(true)` + `write_all` + `sync_all` + atomic POSIX `rename`)
// under concurrent writers and arbitrary power-loss crashes.
//
// Run with:
//   just formal-check
//   quint typecheck formal/settings_persistence.qnt
//   quint run formal/settings_persistence.qnt --invariant=inv --max-samples=1000 --max-steps=50

module settings_persistence {
    pure val WRITERS: Set[int] = Set(1, 2)

    // Per-writer in-flight sibling temp file state.
    // phase in { "idle", "writing", "synced" }
    type WriterState = {
        phase: str,
        tmpId: int,
        version: int,
        synced: bool,
    }

    // Durable target (`settings.json`) and crash/sync history.
    var durableTarget: int
    var targetCorrupt: bool
    var nextSeq: int
    var syncedVersions: Set[int]
    var committedVersions: Set[int]
    var orphanTmps: Set[int]
    var writers: int -> WriterState

    pure val IDLE_WRITER: WriterState = {
        phase: "idle",
        tmpId: 0,
        version: 0,
        synced: false,
    }

    action init = all {
        durableTarget' = 0,
        targetCorrupt' = false,
        nextSeq' = 0,
        syncedVersions' = Set(),
        committedVersions' = Set(0),
        orphanTmps' = Set(),
        writers' = WRITERS.mapBy(_ => IDLE_WRITER),
    }

    // OpenOptions::new().write(true).create_new(true).open(.settings.json.tmp.<pid>.<seq>)
    // Monotonic nextSeq guarantees collision-free sibling temp files across writers.
    action beginWrite(w: int): bool = all {
        w.in(WRITERS),
        writers.get(w).phase == "idle",
        nextSeq < 60,
        val seq = nextSeq + 1
        all {
            nextSeq' = seq,
            writers' = writers.set(w, {
                phase: "writing",
                tmpId: seq,
                version: seq,
                synced: false,
            }),
            durableTarget' = durableTarget,
            targetCorrupt' = targetCorrupt,
            syncedVersions' = syncedVersions,
            committedVersions' = committedVersions,
            orphanTmps' = orphanTmps,
        }
    }

    // file.write_all(body) + file.write_all(b"\n") + file.sync_all()
    action writeAndSync(w: int): bool = all {
        w.in(WRITERS),
        writers.get(w).phase == "writing",
        val st = writers.get(w)
        all {
            writers' = writers.set(w, {
                phase: "synced",
                tmpId: st.tmpId,
                version: st.version,
                synced: true,
            }),
            syncedVersions' = syncedVersions.union(Set(st.version)),
            durableTarget' = durableTarget,
            targetCorrupt' = targetCorrupt,
            nextSeq' = nextSeq,
            committedVersions' = committedVersions,
            orphanTmps' = orphanTmps,
        }
    }

    // I/O failure during write_all or sync_all: unlink temp file, target untouched.
    action writeFailCleanup(w: int): bool = all {
        w.in(WRITERS),
        writers.get(w).phase == "writing",
        writers' = writers.set(w, IDLE_WRITER),
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        nextSeq' = nextSeq,
        syncedVersions' = syncedVersions,
        committedVersions' = committedVersions,
        orphanTmps' = orphanTmps,
    }

    // Atomic POSIX rename(tmp_path, settings_path).
    // Fault model: renaming an unsynced temp file WOULD corrupt settings.json on
    // power loss; enforcing `st.synced` is what preserves `noTornSettingsFile`.
    action atomicRenameCommit(w: int): bool = all {
        w.in(WRITERS),
        writers.get(w).phase == "synced",
        val st = writers.get(w)
        all {
            st.synced,
            durableTarget' = st.version,
            targetCorrupt' = (targetCorrupt or not(st.synced)),
            committedVersions' = committedVersions.union(Set(st.version)),
            writers' = writers.set(w, IDLE_WRITER),
            nextSeq' = nextSeq,
            syncedVersions' = syncedVersions,
            orphanTmps' = orphanTmps,
        }
    }

    // Rename failure: unlink temp file, previous durable target stays intact.
    action renameFailCleanup(w: int): bool = all {
        w.in(WRITERS),
        writers.get(w).phase == "synced",
        writers' = writers.set(w, IDLE_WRITER),
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        nextSeq' = nextSeq,
        syncedVersions' = syncedVersions,
        committedVersions' = committedVersions,
        orphanTmps' = orphanTmps,
    }

    // Power loss / crash at any point: in-flight temp files become orphans on disk,
    // all writers reset to idle, and durableTarget remains at the last completed
    // atomic rename without tearing.
    action crashAndRecover = {
        val activeTmps = WRITERS
            .filter(w => writers.get(w).phase != "idle")
            .map(w => writers.get(w).tmpId)
        all {
            orphanTmps' = orphanTmps.union(activeTmps),
            writers' = WRITERS.mapBy(_ => IDLE_WRITER),
            durableTarget' = durableTarget,
            targetCorrupt' = targetCorrupt,
            nextSeq' = nextSeq,
            syncedVersions' = syncedVersions,
            committedVersions' = committedVersions,
        }
    }

    action step = any {
        nondet w = WRITERS.oneOf()
        beginWrite(w),

        nondet w = WRITERS.oneOf()
        writeAndSync(w),

        nondet w = WRITERS.oneOf()
        writeFailCleanup(w),

        nondet w = WRITERS.oneOf()
        atomicRenameCommit(w),

        nondet w = WRITERS.oneOf()
        renameFailCleanup(w),

        crashAndRecover,
    }

    // 1. settings.json is never torn by an unsynced rename or mid-write crash.
    val noTornSettingsFile: bool = not(targetCorrupt)

    // 2. Every non-initial durable snapshot came from a completed sync_all() and atomic rename.
    val durableOnlyFromSyncedCommit: bool = all {
        durableTarget.in(committedVersions),
        durableTarget == 0 or durableTarget.in(syncedVersions),
    }

    // 3. Concurrent active writers never collide on sibling temp file IDs or orphan IDs.
    val uniqueTempPaths: bool = all {
        WRITERS.forall(w1 =>
            WRITERS.forall(w2 =>
                (w1 != w2
                    and writers.get(w1).phase != "idle"
                    and writers.get(w2).phase != "idle")
                    implies (writers.get(w1).tmpId != writers.get(w2).tmpId)
            )
        ),
        WRITERS.forall(w =>
            (writers.get(w).phase != "idle") implies not(writers.get(w).tmpId.in(orphanTmps))
        ),
    }

    // 4. Durable target never holds an unissued snapshot version.
    val targetNeverExceedsIssued: bool = durableTarget <= nextSeq

    // 5. Any rename-ready writer holds a synced temp file in syncedVersions.
    val renameOnlyAfterSync: bool =
        WRITERS.forall(w =>
            (writers.get(w).phase == "synced") implies
                (writers.get(w).synced and writers.get(w).version.in(syncedVersions))
        )

    val inv: bool = all {
        noTornSettingsFile,
        durableOnlyFromSyncedCommit,
        uniqueTempPaths,
        targetNeverExceedsIssued,
        renameOnlyAfterSync,
    }
}
