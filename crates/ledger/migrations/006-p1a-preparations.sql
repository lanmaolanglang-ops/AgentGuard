-- Optional fixed-fixture preparation, before any Broker/Worker resource opens.
-- The only authorization state remains grants.state. phase describes preparation.
CREATE TABLE p1a_preparations (
 grant_id BLOB PRIMARY KEY REFERENCES grants(id),
 decision BLOB NOT NULL UNIQUE REFERENCES decisions(id),
 invocation BLOB NOT NULL UNIQUE CHECK(length(invocation)=16),
 session BLOB NOT NULL CHECK(length(session)=16),
 proposal_digest BLOB NOT NULL CHECK(length(proposal_digest)=32),
 activation INTEGER NOT NULL REFERENCES s_activation_history(seq),
 issued_wall INTEGER NOT NULL CHECK(issued_wall>=0),
 issued_mono INTEGER NOT NULL CHECK(issued_mono>=0),
 wall INTEGER NOT NULL CHECK(wall>issued_wall AND wall<=issued_wall+30000),
 mono INTEGER NOT NULL CHECK(mono>issued_mono AND mono<=issued_mono+30000),
 phase TEXT NOT NULL CHECK(phase IN ('pending','attested','closed')),
 begin_request BLOB NOT NULL UNIQUE CHECK(length(begin_request)=16),
 attest_request BLOB UNIQUE REFERENCES s_requests(id) DEFERRABLE INITIALLY DEFERRED,
 final_binding BLOB CHECK(length(final_binding)=32),
 CHECK((attest_request IS NULL)=(final_binding IS NULL)),
 CHECK(phase!='attested' OR final_binding IS NOT NULL)
) STRICT;
CREATE TABLE p1a_preparation_events (
 seq INTEGER PRIMARY KEY CHECK(seq>0),
 request BLOB UNIQUE CHECK(length(request)=16),
 activation INTEGER NOT NULL REFERENCES s_activation_history(seq),
 grant_id BLOB NOT NULL REFERENCES p1a_preparations(grant_id),
 g0_seq INTEGER NOT NULL UNIQUE REFERENCES audit(seq),
 kind TEXT NOT NULL CHECK(kind IN ('begin','cancel','expire','recovery')),
 payload TEXT NOT NULL CHECK(length(payload)<=4096),
 fingerprint BLOB NOT NULL CHECK(length(fingerprint)=32),
 event_digest BLOB NOT NULL CHECK(length(event_digest)=32),
 previous_mac TEXT CHECK(length(previous_mac)=64),
 mac TEXT NOT NULL CHECK(length(mac)=64),
 CHECK((kind='recovery')=(request IS NULL))
) STRICT;
CREATE TRIGGER p1a_preparation_insert BEFORE INSERT ON p1a_preparations
WHEN NEW.phase!='pending' OR NEW.attest_request IS NOT NULL OR NEW.final_binding IS NOT NULL
 OR EXISTS(SELECT 1 FROM p1a_preparations WHERE rowid=NEW.rowid)
 OR NEW.activation!=(SELECT activation FROM s_meta)
 OR NOT EXISTS(SELECT 1 FROM grants g JOIN decisions d ON d.id=g.decision
 WHERE g.id=NEW.grant_id AND g.state='pending' AND d.id=NEW.decision AND d.input_digest=NEW.proposal_digest)
BEGIN SELECT RAISE(ABORT,'P1A preparation binding'); END;
CREATE TRIGGER p1a_preparation_update BEFORE UPDATE ON p1a_preparations
WHEN NEW.grant_id IS NOT OLD.grant_id OR NEW.decision IS NOT OLD.decision
 OR NEW.invocation IS NOT OLD.invocation OR NEW.session IS NOT OLD.session
 OR NEW.proposal_digest IS NOT OLD.proposal_digest OR NEW.activation IS NOT OLD.activation
 OR NEW.issued_wall IS NOT OLD.issued_wall OR NEW.issued_mono IS NOT OLD.issued_mono
 OR NEW.wall IS NOT OLD.wall OR NEW.mono IS NOT OLD.mono OR NEW.begin_request IS NOT OLD.begin_request
 OR NEW.rowid IS NOT OLD.rowid
 OR NOT ((OLD.phase='pending' AND NEW.phase='attested' AND NEW.attest_request IS NOT NULL AND NEW.final_binding IS NOT NULL)
  OR (OLD.phase IN ('pending','attested') AND NEW.phase='closed'
   AND NEW.attest_request IS OLD.attest_request AND NEW.final_binding IS OLD.final_binding))
BEGIN SELECT RAISE(ABORT,'P1A immutable preparation'); END;
CREATE TRIGGER p1a_preparation_no_delete BEFORE DELETE ON p1a_preparations
BEGIN SELECT RAISE(ABORT,'P1A immutable preparation'); END;
CREATE TRIGGER p1a_preparation_events_insert BEFORE INSERT ON p1a_preparation_events
WHEN EXISTS(SELECT 1 FROM p1a_preparation_events WHERE rowid=NEW.rowid)
 OR EXISTS(SELECT 1 FROM s_requests WHERE id=NEW.request)
 OR EXISTS(SELECT 1 FROM p1a_results WHERE request=NEW.request)
 OR EXISTS(SELECT 1 FROM audit WHERE request=NEW.request)
BEGIN SELECT RAISE(ABORT,'P1A preparation request conflict'); END;
CREATE TRIGGER p1a_preparation_events_no_update BEFORE UPDATE ON p1a_preparation_events
BEGIN SELECT RAISE(ABORT,'P1A immutable preparation event'); END;
CREATE TRIGGER p1a_preparation_events_no_delete BEFORE DELETE ON p1a_preparation_events
BEGIN SELECT RAISE(ABORT,'P1A immutable preparation event'); END;
CREATE TRIGGER p1a_preparation_s_request BEFORE INSERT ON s_requests
WHEN EXISTS(SELECT 1 FROM p1a_preparation_events WHERE request=NEW.id)
BEGIN SELECT RAISE(ABORT,'P1A preparation request conflict'); END;
CREATE TRIGGER p1a_preparation_g0_request BEFORE INSERT ON audit
WHEN NEW.request IS NOT NULL AND (EXISTS(SELECT 1 FROM p1a_preparation_events WHERE request=NEW.request)
 OR EXISTS(SELECT 1 FROM p1a_preparations WHERE grant_id=NEW.grant_id))
BEGIN SELECT RAISE(ABORT,'P1A preparation legacy conflict'); END;
CREATE TRIGGER p1a_preparation_result_request BEFORE INSERT ON p1a_results
WHEN EXISTS(SELECT 1 FROM p1a_preparation_events WHERE request=NEW.request)
BEGIN SELECT RAISE(ABORT,'P1A preparation request conflict'); END;

-- Preserve legacy binding checks; explicit v6 grants bind initial proposal and final snapshot separately.
DROP VIEW s_binding_faults;
CREATE VIEW s_binding_faults AS
SELECT 'grant' AS kind FROM s_grants s JOIN grants g ON g.id=s.grant_id
 JOIN decisions d ON d.id=g.decision JOIN s_prepared p ON p.id=s.prepared
 WHERE s.decision!=d.id OR p.activation!=s.activation
    OR (NOT EXISTS(SELECT 1 FROM p1a_preparations q WHERE q.grant_id=s.grant_id) AND s.binding!=d.input_digest)
    OR EXISTS(SELECT 1 FROM p1a_preparations q WHERE q.grant_id=s.grant_id
       AND (q.proposal_digest!=d.input_digest OR q.final_binding IS NOT s.binding
        OR q.decision!=s.decision OR q.invocation!=s.invocation OR q.activation!=s.activation))
    OR NOT EXISTS(SELECT 1 FROM s_policy_inputs i WHERE i.decision=s.decision
        AND i.binding=s.binding AND i.activation=s.activation)
UNION ALL SELECT 'approval_binding' FROM s_approval_versions a JOIN s_grants s ON s.grant_id=a.grant_id
 WHERE a.binding!=s.binding
UNION ALL SELECT 'approval_head' FROM s_approval_heads h WHERE h.version!=(
 SELECT max(version) FROM s_approval_versions a WHERE a.id=h.id)
UNION ALL SELECT 'rule_head' FROM s_rules h WHERE h.version!=(
 SELECT max(version) FROM s_rule_versions v WHERE v.id=h.id)
UNION ALL SELECT 'claim' FROM s_approval_claims c
 JOIN s_approval_versions a ON a.id=c.approval AND a.version=c.version
 JOIN s_reservations r ON r.id=c.reservation JOIN s_audit u ON u.seq=c.audit_seq
 WHERE a.grant_id!=c.grant_id OR r.grant_id!=c.grant_id OR r.approval!=c.approval
    OR r.audit_seq!=c.audit_seq OR u.kind!='reserve' OR u.grant_id!=c.grant_id
UNION ALL SELECT 'rule' FROM s_rules r WHERE r.used != (
 SELECT count(*) FROM s_approval_claims c JOIN s_approval_versions a
 ON a.id=c.approval AND a.version=c.version WHERE a.rule_id=r.id)
UNION ALL SELECT 'reservation' FROM s_reservations r
 JOIN g0_reservations g ON g.grant_id=r.grant_id JOIN nonces n ON n.hash=r.nonce_hash
 JOIN s_approval_claims c ON c.approval=r.approval
 JOIN s_grants s ON s.grant_id=r.grant_id
 WHERE g.nonce_hash!=r.nonce_hash OR n.grant_id!=r.grant_id OR c.reservation!=r.id
    OR g.wall_deadline!=r.wall OR g.mono_deadline!=r.mono OR s.activation!=r.activation
UNION ALL SELECT 'reserved_group' FROM s_grants s JOIN grants g ON g.id=s.grant_id
 WHERE (g.wall_deadline IS NOT NULL) != EXISTS(SELECT 1 FROM s_reservations r WHERE r.grant_id=g.id)
UNION ALL SELECT 'consume_group' FROM s_grants s JOIN grants g ON g.id=s.grant_id
 WHERE (g.state='consumed') != EXISTS(SELECT 1 FROM s_launch_once l WHERE l.grant_id=g.id)
UNION ALL SELECT 'launch' FROM s_launch_once l JOIN s_audit a ON a.seq=l.audit_seq
 WHERE a.kind!='consume' OR a.grant_id!=l.grant_id OR NOT EXISTS(
 SELECT 1 FROM s_execution_facts f WHERE f.grant_id=l.grant_id AND f.kind='launch_registered' AND f.audit_seq=a.seq)
UNION ALL SELECT 'request' FROM s_requests r JOIN s_audit a ON a.seq=r.audit_seq
 WHERE a.request IS NOT r.id OR a.grant_id IS NOT r.grant_id OR a.kind!=r.kind OR a.activation!=r.activation
    OR (r.kind IN ('reserve','consume'))!=(r.reservation IS NOT NULL)
    OR (r.kind='consume')!=(r.launch IS NOT NULL)
    OR (r.kind='reserve' AND NOT EXISTS(SELECT 1 FROM s_reservations x
         WHERE x.id=r.reservation AND x.grant_id=r.grant_id AND x.audit_seq=r.audit_seq))
    OR (r.kind='consume' AND NOT EXISTS(SELECT 1 FROM s_launch_once x
         WHERE x.id=r.launch AND x.reservation=r.reservation AND x.grant_id=r.grant_id AND x.audit_seq=r.audit_seq))
UNION ALL SELECT 'audit_request' FROM s_audit a WHERE a.request IS NOT NULL AND NOT EXISTS(
 SELECT 1 FROM s_requests r WHERE r.id=a.request AND r.audit_seq=a.seq)
UNION ALL SELECT 'missing_receipt' FROM s_audit a WHERE a.kind IN ('reserve','consume') AND a.request IS NULL
UNION ALL SELECT 'g0_link' FROM s_audit a JOIN audit g ON g.seq=a.g0_seq
 WHERE g.grant_id IS NOT a.grant_id OR g.request IS NOT NULL
    OR (a.kind='reserve' AND (g.kind!='transition' OR g.state!='reserved'))
    OR (a.kind='consume' AND (g.kind!='transition' OR g.state!='consumed'))
UNION ALL SELECT 'g0_audit' FROM audit a JOIN s_grants s ON s.grant_id=a.grant_id
 WHERE NOT (a.kind='transition' AND a.state='created') AND NOT EXISTS(SELECT 1 FROM p1a_preparation_events e WHERE e.g0_seq=a.seq AND e.grant_id=a.grant_id) AND NOT EXISTS(
 SELECT 1 FROM s_audit u WHERE u.g0_seq=a.seq AND u.grant_id=a.grant_id);
