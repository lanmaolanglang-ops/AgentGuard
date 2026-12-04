"""Emit allowlisted synthetic diagnostics, never raw process output or identity values."""
import argparse
import json
import re
from pathlib import Path
from zipfile import ZipFile

KNOWN_CHECKS = {
    'native_windows_uia_identity', 'native_least_privilege_capabilities', 'actual_core_start_via_uia',
    'untrusted_cli_parent_rejected', 'seven_real_agents_l0', 'native_approval_default_reject_focus',
    'actual_core_deny_before_launch', 'actual_single_use_approval_and_observed_execution',
    'native_floating_window', 'approval_window_reopens_after_close', 'actual_i08_readonly_replay',
    'actual_redacted_page_export', 'actual_core_retention_settings', 'actual_disconnect_disables_permission',
    'actual_restart_no_authorization_restoration', 'historical_replay_explicit_mac_boundary',
    'ui_close_preserves_core_and_reopen_reconnects', 'actual_core_audit_canary_redacted_end_to_end',
}
KNOWN_CODES = {'untrusted_cli_process_failed', 'untrusted_cli_empty_stdout', 'control_connect',
               'server_identity', 'server_hello', 'connect', 'connect_timeout', 'ui_image_mismatch',
               'peer_mismatch', 'synthetic_canary_detected', 'audit_canary_helper_json'}
KNOWN_CODES.update({'direct_boundary_transport', 'direct_boundary_diagnostic_shape',
                    'direct_boundary_identity', 'direct_boundary_identity_keys',
                    'direct_boundary_principal_fields', 'direct_boundary_error',
                    'direct_boundary_reply', 'direct_boundary_status', 'direct_boundary_activity',
                    'direct_boundary_agent_scope', 'direct_boundary_authority', 'direct_boundary_core_changed',
                    'parent_predicate_helper_process', 'parent_predicate_helper_json',
                    'parent_predicate_helper_failed', 'parent_predicate_scope',
                    'parent_predicate_binary_binding', 'parent_predicate_manifest',
                    'parent_predicate_process', 'parent_predicate_exact_reply',
                    'parent_predicate_authority', 'parent_predicate_cleanup',
                    'parent_fixture_client_exit', 'parent_fixture_exact_denial',
                    'parent_fixture_core_early_exit', 'parent_fixture_start_timeout'})


def bounded_json(archive, name):
    if name not in archive.namelist():
        return None
    if archive.getinfo(name).file_size > 2 * 1024 * 1024:
        raise ValueError('diagnostic_json_too_large')
    return json.loads(archive.read(name).decode('utf-8-sig'))


def integer(value):
    return value if type(value) is int else None


def known_code(value):
    return value if isinstance(value, str) and value in KNOWN_CODES else None


def error_facts(value):
    text = str(value)
    kind = re.match(r'(Error|SyntaxError|AssertionError|TimeoutError):', text)
    first = text.splitlines()[0] if text else ''
    code = first.partition(': ')[2]
    positions = re.findall(r'/ui/tools/native-test\.mjs:(\d+):(\d+)', text)
    position = positions[-1] if positions else None
    return {'type': kind[1] if kind else 'unclassified',
            'code': code if code in KNOWN_CODES else None,
            'native_test_line': int(position[0]) if position else None,
            'native_test_column': int(position[1]) if position else None}


def attempt_facts(attempt):
    if not isinstance(attempt, dict):
        return {'present': False}
    stderr = str(attempt.get('stderr', ''))
    matched = re.search(r'control_connect_failed attempts=(\d+) last_error=([a-z_]+) elapsed_ms=(\d+)', stderr)
    transport = None
    if matched:
        transport = {'attempts': int(matched[1]),
                     'last_error': matched[2] if matched[2] in KNOWN_CODES else 'unclassified',
                     'elapsed_ms': int(matched[3])}
    response_code = None
    identity = None
    for line in stderr.splitlines():
        if line.startswith('server_identity_mismatch:'):
            try:
                raw = json.loads(line.partition(':')[2])
                fields = ('sid', 'logon_sid', 'authentication_luid', 'integrity_sid', 'restricted',
                          'restricting_sids', 'deny_only_sids', 'token_groups', 'token_privileges',
                          'token_has_restrictions', 'token_elevation', 'token_app_container', 'token_mandatory_policy')
                names = {'expected_server_pid_matches', 'principal_matches', 'image_sha256_matches',
                         'privilege_luid_set_matches'}
                identity = {key: value for key, value in raw.items() if key in names and type(value) is bool}
                nested = raw.get('principal_fields', {})
                identity['principal_fields'] = {name + '_matches': nested[name + '_matches'] for name in fields
                                               if type(nested.get(name + '_matches')) is bool}
            except (ValueError, TypeError, AttributeError):
                identity = {'invalid_diagnostic': True}
            continue
        try:
            parsed = json.loads(line)
        except (ValueError, TypeError):
            continue
        if isinstance(parsed, dict) and known_code(parsed.get('code')):
            response_code = known_code(parsed['code'])
    try:
        stdout_reply = json.loads(attempt.get('stdout', ''))
    except (ValueError, TypeError):
        stdout_reply = None
    stdout_reply = stdout_reply if isinstance(stdout_reply, dict) else {}
    stdout_error = stdout_reply.get('error')
    stdout_error = stdout_error if isinstance(stdout_error, dict) else {}
    return {'present': True, 'op_is_status': attempt.get('request') == {'op': 'status'},
            'elapsed_ms': integer(attempt.get('elapsed_ms')), 'exit_code': integer(attempt.get('status')),
            'signal_present': attempt.get('signal') is not None, 'spawn_error_present': attempt.get('error') is not None,
            'stdout_empty': not str(attempt.get('stdout', '')).strip(),
            'stdout_reply_ok': stdout_reply.get('ok') if type(stdout_reply.get('ok')) is bool else None,
            'stdout_reply_error_code': known_code(stdout_error.get('code')),
            'stderr_present': bool(stderr), 'response_error_code': response_code, 'transport': transport,
            'server_identity_comparison': identity}


def parent_facts(parent):
    if not isinstance(parent, dict) or not parent:
        return {'present': False}
    return {'present': True, 'result': parent.get('result') if parent.get('result') in ('PASS', 'FAIL') else None,
            'error_code': known_code(parent.get('error_code')), 'attempt': attempt_facts(parent.get('attempt')),
            'scope_is_independent': parent.get('scope') == 'independent_ui_parent_predicate_fixture'}


def summarize(path, head):
    with ZipFile(path) as archive:
        summary = bounded_json(archive, 'summary.json')
        if not isinstance(summary, dict) or summary.get('head') != head:
            return None
        native = bounded_json(archive, 'product-gui/native.json') or {}
        checks = native.get('checks', [])
        errors = native.get('errors', [])
        processes = bounded_json(archive, 'core-processes/summary.json') or {}
        process_checks = processes.get('checks', [])
        contention = next((row for row in process_checks if row.get('id') == 'control-connection-contention'), {})
        attempt = bounded_json(archive, 'product-gui/native-untrusted-parent-attempt.json')
        result = lambda value: value if value in ['PASS', 'FAIL'] else 'NOT_AVAILABLE'
        return {'format': 'agentguard-synthetic-ci-diagnostic-v1', 'head': head,
                'evidence_file': path.name, 'integrated_result': result(summary.get('result')),
                'process_total': len(process_checks), 'process_passed': sum(row.get('status') == 'PASS' for row in process_checks),
                'contention_result': result(contention.get('status')),
                'native_result': result(native.get('result')),
                'native_checks': [check for check in checks if check in KNOWN_CHECKS],
                'unknown_native_check_count': sum(check not in KNOWN_CHECKS for check in checks),
                'native_error_count': len(errors), 'native_errors': [error_facts(error) for error in errors[:8]],
                'untrusted_parent_attempt': attempt_facts(attempt),
                'independent_parent_predicate': parent_facts(bounded_json(archive, 'product-gui/native-parent-predicate.json')),
                'scope': 'synthetic diagnostics only; not acceptance or archive-integrity proof'}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence-root', type=Path, required=True)
    parser.add_argument('--head', required=True)
    parser.add_argument('--native-directory', type=Path, help='Separate diagnostic run; never full acceptance')
    args = parser.parse_args()
    if not re.fullmatch(r'[0-9a-f]{40}', args.head):
        raise SystemExit('invalid_expected_head')
    emitted = 0
    if args.native_directory:
        def read(name):
            path = args.native_directory / name
            return json.loads(path.read_text(encoding='utf-8-sig')) if path.is_file() and path.stat().st_size <= 2 * 1024 * 1024 else {}
        identity = read('identity.json')
        if not isinstance(identity, dict) or identity.get('head') != args.head or identity.get('scope') != 'diagnostic-only':
            print(json.dumps({'format': 'agentguard-native-diagnostic-only-v1', 'expected_head': args.head,
                              'scope': 'Diagnostic subset only; not full acceptance',
                              'diagnostic_status': 'missing_or_mismatched_identity'}), flush=True)
            raise SystemExit(1)
        native = read('native.json')
        facts = {'format': 'agentguard-native-diagnostic-only-v1', 'head': args.head,
                 'scope': 'Diagnostic subset only; not full acceptance',
                 'native_result': native.get('result') if native.get('result') in ('PASS','FAIL') else 'NOT_AVAILABLE',
                 'native_checks': [check for check in native.get('checks', []) if check in KNOWN_CHECKS],
                 'native_errors': [error_facts(error) for error in native.get('errors', [])[:8]],
                 'untrusted_parent_attempt': attempt_facts(read('native-untrusted-parent-attempt.json')),
                 'independent_parent_predicate': parent_facts(read('native-parent-predicate.json'))}
        print(json.dumps(facts, ensure_ascii=True), flush=True)
        raise SystemExit(0)
    for path in sorted(args.evidence_root.glob(args.head[:12] + '-*.zip')):
        if not re.fullmatch(r'[0-9a-f]{12}-[0-9a-f]{8}\.zip', path.name):
            continue
        try:
            facts = summarize(path, args.head)
        except Exception:
            facts = {'format': 'agentguard-synthetic-ci-diagnostic-v1', 'head': args.head,
                     'evidence_file': path.name, 'diagnostic_status': 'unreadable'}
        if facts is not None:
            print(json.dumps(facts, ensure_ascii=True), flush=True)
            emitted += 1
    if not emitted:
        print(json.dumps({'format': 'agentguard-synthetic-ci-diagnostic-v1', 'head': args.head,
                          'diagnostic_status': 'no_matching_evidence'}), flush=True)
