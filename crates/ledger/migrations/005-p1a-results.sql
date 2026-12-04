-- Optional P1-A result journal. Migrations 001--004 remain unchanged.
-- Grant state and the original G0 execution witness are not rewritten.
CREATE TABLE p1a_results (
    seq INTEGER PRIMARY KEY CHECK(seq>0),
    request BLOB NOT NULL UNIQUE CHECK(length(request)=16),
    activation INTEGER NOT NULL REFERENCES s_activation_history(seq),
    grant_id BLOB NOT NULL UNIQUE REFERENCES s_grants(grant_id),
    launch BLOB NOT NULL UNIQUE REFERENCES s_launch_once(id),
    payload TEXT NOT NULL CHECK(length(payload)<=4096),
    fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
    event_digest BLOB NOT NULL CHECK(length(event_digest)=32),
    previous_mac TEXT CHECK(length(previous_mac)=64),
    mac TEXT NOT NULL CHECK(length(mac)=64)
) STRICT;
CREATE TRIGGER p1a_results_insert BEFORE INSERT ON p1a_results
WHEN EXISTS(SELECT 1 FROM p1a_results WHERE rowid=NEW.rowid)
 OR EXISTS(SELECT 1 FROM s_requests WHERE id=NEW.request)
 OR EXISTS(SELECT 1 FROM audit WHERE request=NEW.request)
 OR NOT EXISTS(SELECT 1 FROM s_launch_once l JOIN s_grants s ON s.grant_id=l.grant_id
   JOIN grants g ON g.id=l.grant_id
   WHERE l.id=NEW.launch AND l.grant_id=NEW.grant_id AND g.state='consumed'
   AND s.activation=NEW.activation AND NEW.activation=(SELECT activation FROM s_meta))
BEGIN SELECT RAISE(ABORT,'P1A result binding'); END;
CREATE TRIGGER p1a_results_no_update BEFORE UPDATE ON p1a_results
BEGIN SELECT RAISE(ABORT,'P1A immutable result'); END;
CREATE TRIGGER p1a_results_no_delete BEFORE DELETE ON p1a_results
BEGIN SELECT RAISE(ABORT,'P1A immutable result'); END;
CREATE TRIGGER p1a_s_request_namespace BEFORE INSERT ON s_requests
WHEN EXISTS(SELECT 1 FROM p1a_results WHERE request=NEW.id)
BEGIN SELECT RAISE(ABORT,'P1A global request conflict'); END;
CREATE TRIGGER p1a_g0_request_namespace BEFORE INSERT ON audit
WHEN NEW.request IS NOT NULL AND EXISTS(SELECT 1 FROM p1a_results WHERE request=NEW.request)
BEGIN SELECT RAISE(ABORT,'P1A global request conflict'); END;
