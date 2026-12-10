// Formal state-machine specification of Slowpage's atomic settings persistence
// (apps/macos/src/settings_store.rs: sibling temp file + write_all + sync_all + rename)
// and crash-recovery consistency.
//
// Run with:
//   just formal-check
//   quint typecheck formal/settings_persistence.qnt
//   quint run formal/settings_persistence.qnt --invariant=inv

module settings_persistence {
    // Version 0 represents the initial absent/default settings state.
    // Positive integers represent monotonically issued serialized SettingsFile snapshots.
    var durableTarget: int
    var targetCorrupt: bool

    // Sibling temp file state (.settings.json.tmp.<pid>.<seq>).
    var tmpExists: bool
    var tmpVersion: int
    var tmpSynced: bool

    // Writer process state.
    // Phases: "idle" | "writing" | "synced"
    var writerPhase: str
    var nextSeq: int
    var inFlightVersion: int
    var lastCommitted: int

    action init = all {
        durableTarget' = 0,
        targetCorrupt' = false,
        tmpExists' = false,
        tmpVersion' = 0,
        tmpSynced' = false,
        writerPhase' = "idle",
        nextSeq' = 0,
        inFlightVersion' = 0,
        lastCommitted' = 0,
    }

    // OpenOptions::new().write(true).create_new(true).open(&tmp_path)
    action beginWrite = all {
        writerPhase == "idle",
        nextSeq < 100,
        nextSeq' = nextSeq + 1,
        inFlightVersion' = nextSeq + 1,
        tmpExists' = true,
        tmpVersion' = nextSeq + 1,
        tmpSynced' = false,
        writerPhase' = "writing",
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        lastCommitted' = lastCommitted,
    }

    // file.write_all(body) + file.write_all(b"\n") + file.sync_all()
    action writeAndSync = all {
        writerPhase == "writing",
        tmpExists,
        tmpSynced' = true,
        writerPhase' = "synced",
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        tmpExists' = tmpExists,
        tmpVersion' = tmpVersion,
        nextSeq' = nextSeq,
        inFlightVersion' = inFlightVersion,
        lastCommitted' = lastCommitted,
    }

    // I/O failure during write_all or sync_all: remove temp file, leave target intact.
    action writeFailCleanup = all {
        writerPhase == "writing",
        tmpExists' = false,
        tmpVersion' = 0,
        tmpSynced' = false,
        writerPhase' = "idle",
        inFlightVersion' = 0,
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        nextSeq' = nextSeq,
        lastCommitted' = lastCommitted,
    }

    // Atomic POSIX rename(tmp_path, settings_path) after sync_all succeeds.
    action atomicRenameCommit = all {
        writerPhase == "synced",
        tmpExists,
        tmpSynced,
        durableTarget' = tmpVersion,
        targetCorrupt' = false,
        lastCommitted' = tmpVersion,
        tmpExists' = false,
        tmpVersion' = 0,
        tmpSynced' = false,
        writerPhase' = "idle",
        inFlightVersion' = 0,
        nextSeq' = nextSeq,
    }

    // Rename error: remove temp file, leave previous durable target intact.
    action renameFailCleanup = all {
        writerPhase == "synced",
        tmpExists' = false,
        tmpVersion' = 0,
        tmpSynced' = false,
        writerPhase' = "idle",
        inFlightVersion' = 0,
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        nextSeq' = nextSeq,
        lastCommitted' = lastCommitted,
    }

    // Crash / power loss at any point, followed by process restart.
    // Because writes only target a sibling temp file and rename is atomic on a
    // synced file, settings.json is either the previous committed snapshot or
    // (if rename already completed) the newly committed snapshot — never torn.
    action crashAndRecover = all {
        durableTarget' = durableTarget,
        targetCorrupt' = targetCorrupt,
        tmpExists' = false,
        tmpVersion' = 0,
        tmpSynced' = false,
        writerPhase' = "idle",
        inFlightVersion' = 0,
        nextSeq' = nextSeq,
        lastCommitted' = lastCommitted,
    }

    action step = any {
        beginWrite,
        writeAndSync,
        writeFailCleanup,
        atomicRenameCommit,
        renameFailCleanup,
        crashAndRecover,
    }

    // Safety invariant 1: settings.json is never torn or partially written.
    val noTornSettingsFile = not(targetCorrupt)

    // Safety invariant 2: durable state never regresses behind the last acknowledged commit.
    val durableMonotonic = durableTarget >= lastCommitted

    // Safety invariant 3: a rename-ready writer always holds a synced temp file.
    val renameOnlyAfterSync = (writerPhase == "synced") implies (tmpExists and tmpSynced)

    // Safety invariant 4: durable target never contains an unissued version.
    val targetNeverExceedsIssued = durableTarget <= nextSeq

    // Safety invariant 5: after recovery or while idle, durableTarget matches lastCommitted.
    val recoveryConsistency = (writerPhase == "idle") implies (durableTarget == lastCommitted)

    val inv = all {
        noTornSettingsFile,
        durableMonotonic,
        renameOnlyAfterSync,
        targetNeverExceedsIssued,
        recoveryConsistency,
    }
}
