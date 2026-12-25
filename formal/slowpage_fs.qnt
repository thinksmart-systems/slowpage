// Formal state-machine specification of Slowpage's `/mnt/slowpage` `aP`
// FileServer (`crates/library/src/slowpage_fs/server.rs`): fid lifecycle
// (`walk` -> `open` -> `read`/`write` -> `clunk`), structural read-only
// enforcement on library/annotation views, exclusive reply-writer locking,
// bounded per-fid write buffering, and validated commit-on-clunk into
// single-writer `annotations.sqlite`. Run with `just formal-check`.

module slowpage_fs {
    pure val FIDS: Set[int] = Set(1, 2)
    pure val MAX_WRITE_BUFFER: int = 4

    // Per-fid state inside a SlowpageFs session.
    // target in { "none", "ro", "replies" }
    // mode in { "none", "read", "write", "write_exclusive" }
    type FidState = {
        bound: bool,
        target: str,
        mode: str,
        bufferedBytes: int,
        payloadValid: bool,
    }

    var fids: int -> FidState
    var exclusiveHolder: int
    var committedReplies: int
    var roWriteViolation: bool
    var invalidCommitViolation: bool

    pure val UNBOUND_FID: FidState = {
        bound: false,
        target: "none",
        mode: "none",
        bufferedBytes: 0,
        payloadValid: false,
    }

    action init = all {
        fids' = FIDS.mapBy(_ => UNBOUND_FID),
        exclusiveHolder' = 0,
        committedReplies' = 0,
        roWriteViolation' = false,
        invalidCommitViolation' = false,
    }

    // Bind an unused fid to either a read-only view ("ro") or `/replies`.
    action walk(f: int, target: str): bool = all {
        f.in(FIDS),
        target == "ro" or target == "replies",
        not(fids.get(f).bound),
        fids' = fids.set(f, {
            bound: true,
            target: target,
            mode: "none",
            bufferedBytes: 0,
            payloadValid: false,
        }),
        exclusiveHolder' = exclusiveHolder,
        committedReplies' = committedReplies,
        roWriteViolation' = roWriteViolation,
        invalidCommitViolation' = invalidCommitViolation,
    }

    // Open any bound, unopened fid for read access.
    action openRead(f: int): bool = all {
        f.in(FIDS),
        fids.get(f).bound,
        fids.get(f).mode == "none",
        val st = fids.get(f)
        all {
            fids' = fids.set(f, {
                bound: true,
                target: st.target,
                mode: "read",
                bufferedBytes: 0,
                payloadValid: false,
            }),
            exclusiveHolder' = exclusiveHolder,
            committedReplies' = committedReplies,
            roWriteViolation' = roWriteViolation,
            invalidCommitViolation' = invalidCommitViolation,
        }
    }

    // Open a bound, unopened fid for write or exclusive write.
    // Production (`enforceReadOnly = true`) rejects "ro" targets with NoAccess
    // and enforces mutual exclusion on `write_exclusive` reply handles.
    action openWrite(f: int, exclusive: bool, enforceReadOnly: bool): bool = all {
        f.in(FIDS),
        fids.get(f).bound,
        fids.get(f).mode == "none",
        val st = fids.get(f)
        val nextMode = if (exclusive) "write_exclusive" else "write"
        val isRoViolation = st.target == "ro"
        all {
            enforceReadOnly implies not(isRoViolation),
            exclusive implies (exclusiveHolder == 0 or exclusiveHolder == f),
            fids' = fids.set(f, {
                bound: true,
                target: st.target,
                mode: nextMode,
                bufferedBytes: 0,
                payloadValid: false,
            }),
            exclusiveHolder' = if (exclusive and not(isRoViolation)) f else exclusiveHolder,
            committedReplies' = committedReplies,
            roWriteViolation' = (roWriteViolation or isRoViolation),
            invalidCommitViolation' = invalidCommitViolation,
        }
    }

    // Buffer a bounded JSON reply chunk on an open writable fid.
    action writeChunk(f: int, valid: bool): bool = all {
        f.in(FIDS),
        fids.get(f).bound,
        fids.get(f).mode == "write" or fids.get(f).mode == "write_exclusive",
        fids.get(f).bufferedBytes < MAX_WRITE_BUFFER,
        val st = fids.get(f)
        all {
            fids' = fids.set(f, {
                bound: true,
                target: st.target,
                mode: st.mode,
                bufferedBytes: st.bufferedBytes + 1,
                payloadValid: valid,
            }),
            exclusiveHolder' = exclusiveHolder,
            committedReplies' = committedReplies,
            roWriteViolation' = roWriteViolation,
            invalidCommitViolation' = invalidCommitViolation,
        }
    }

    // Clunk a fid: commit buffered reply iff opened writable on "replies" with
    // non-empty validated payload; always release any held exclusive lock.
    action clunkCommit(f: int, enforceValidation: bool): bool = all {
        f.in(FIDS),
        fids.get(f).bound,
        val st = fids.get(f)
        val isWritableReply =
            st.target == "replies"
                and (st.mode == "write" or st.mode == "write_exclusive")
                and st.bufferedBytes > 0
        val willCommit =
            isWritableReply and (st.payloadValid or not(enforceValidation))
        val badCommit = willCommit and not(st.payloadValid)
        all {
            fids' = fids.set(f, UNBOUND_FID),
            exclusiveHolder' = if (exclusiveHolder == f) 0 else exclusiveHolder,
            committedReplies' = if (willCommit) committedReplies + 1 else committedReplies,
            roWriteViolation' = roWriteViolation,
            invalidCommitViolation' = (invalidCommitViolation or badCommit),
        }
    }

    // Abort / client disconnect: discard buffered bytes and release any held lock.
    action clunkAbort(f: int): bool = all {
        f.in(FIDS),
        fids.get(f).bound,
        fids' = fids.set(f, UNBOUND_FID),
        exclusiveHolder' = if (exclusiveHolder == f) 0 else exclusiveHolder,
        committedReplies' = committedReplies,
        roWriteViolation' = roWriteViolation,
        invalidCommitViolation' = invalidCommitViolation,
    }

    action step = any {
        nondet f = FIDS.oneOf()
        nondet target = Set("ro", "replies").oneOf()
        walk(f, target),

        nondet f = FIDS.oneOf()
        openRead(f),

        nondet f = FIDS.oneOf()
        nondet exclusive = Set(true, false).oneOf()
        openWrite(f, exclusive, true),

        nondet f = FIDS.oneOf()
        nondet valid = Set(true, false).oneOf()
        writeChunk(f, valid),

        nondet f = FIDS.oneOf()
        clunkCommit(f, true),

        nondet f = FIDS.oneOf()
        clunkAbort(f),
    }

    // 1. Read-only views never permit write opens.
    val noReadOnlyWrites: bool = all {
        not(roWriteViolation),
        FIDS.forall(f =>
            (fids.get(f).target == "ro") implies
                (fids.get(f).mode == "none" or fids.get(f).mode == "read")
        ),
    }

    // 2. Exclusive reply write lock guarantees mutual exclusion and ownership.
    val exclusiveLockConsistent: bool = all {
        FIDS.forall(f1 =>
            FIDS.forall(f2 =>
                (f1 != f2
                    and fids.get(f1).mode == "write_exclusive"
                    and fids.get(f2).mode == "write_exclusive")
                    implies false
            )
        ),
        (exclusiveHolder != 0) implies (
            exclusiveHolder.in(FIDS)
                and fids.get(exclusiveHolder).bound
                and fids.get(exclusiveHolder).target == "replies"
                and fids.get(exclusiveHolder).mode == "write_exclusive"
        ),
        FIDS.forall(f =>
            (fids.get(f).mode == "write_exclusive") implies (exclusiveHolder == f)
        ),
    }

    // 3. Per-fid write buffers stay strictly bounded within MAX_WRITE_BUFFER.
    val boundedWriteBuffers: bool =
        FIDS.forall(f =>
            fids.get(f).bufferedBytes >= 0 and fids.get(f).bufferedBytes <= MAX_WRITE_BUFFER
        )

    // 4. Only schema-validated reply payloads commit into SQLite.
    val noInvalidReplyCommits: bool = not(invalidCommitViolation)

    // 5. Unbound fids hold neither buffered bytes nor an exclusive lock.
    val unboundFidsClean: bool =
        FIDS.forall(f =>
            not(fids.get(f).bound) implies (
                fids.get(f).mode == "none"
                    and fids.get(f).bufferedBytes == 0
                    and exclusiveHolder != f
            )
        )

    val inv: bool = all {
        noReadOnlyWrites,
        exclusiveLockConsistent,
        boundedWriteBuffers,
        noInvalidReplyCommits,
        unboundFidsClean,
    }

    run validExclusiveReplyCommitTest = init
        .then(walk(1, "replies"))
        .then(openWrite(1, true, true))
        .then(writeChunk(1, true))
        .then(clunkCommit(1, true))
        .expect(inv and committedReplies == 1 and exclusiveHolder == 0)

    run disconnectReleasesExclusiveLockTest = init
        .then(walk(1, "replies"))
        .then(openWrite(1, true, true))
        .then(clunkAbort(1))
        .then(walk(2, "replies"))
        .then(openWrite(2, true, true))
        .expect(inv and exclusiveHolder == 2)

    run invalidPayloadDoesNotCommitTest = init
        .then(walk(1, "replies"))
        .then(openWrite(1, false, true))
        .then(writeChunk(1, false))
        .then(clunkCommit(1, true))
        .expect(inv and committedReplies == 0)

    run readOnlyWriteFaultBreaksInvTest = init
        .then(walk(1, "ro"))
        .then(openWrite(1, false, false))
        .expect(roWriteViolation and not(inv))
}
