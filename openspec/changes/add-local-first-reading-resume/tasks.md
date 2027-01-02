## 1. Local continuity

- [ ] 1.1 Reuse the library's edition and cycle mapping. Test identical files at different paths, ambiguous matches and independent rereads.
- [ ] 1.2 Implement portable locators. Verify EPUB renderer parity with non-BMP text and reflow, PDF rotation and labeled fallback.
- [ ] 1.3 Move resume writes and pending records into one SQLite transaction. Test interrupted migration, retry, recovery and a single read path for the reader, Resume Home and FileServer.
- [ ] 1.4 Separate inspection, return and deliberate continuation across EPUB and PDF. Exercise search, 回看前文, annotations, external note links, footnotes, Alan citations, Agent reads and closing one of two windows.
- [ ] 1.5 Verify offline annotation and restart during inspection, reflow across page boundaries, rapid background and return, immediate close and out-of-order saves.

## 2. Reconciliation

- [ ] 2.1 Verify that late delivery during inspection and reversed acknowledgements preserve the return passage and the latest committed choice.
- [ ] 2.2 Test the headless merge against permutations, duplicate delivery, missing dependencies across restart, conflicting IDs and unrelated parents.
- [ ] 2.3 Offer alternatives without moving the open page. Test explicit backward selection and a concurrent continuation arriving after resolution.

## 3. Opt-in exchange and acceptance

- [ ] 3.1 Specify and verify opt-in, disabling exchange with pending retries, device trust, protected storage, key recovery, revocation and retention before enabling remote exchange.
- [ ] 3.2 Implement one durable exchange path. Test lost acknowledgements, interrupted retrieval and two devices with disjoint online windows.
- [ ] 3.3 Run strict OpenSpec validation, headless store tests and real reader verification via `just verify`. Record product evidence separately from simulated delivery.
- [ ] 3.4 Review and merge implementation with CI. Sync the delivered spec and archive only after acceptance.
