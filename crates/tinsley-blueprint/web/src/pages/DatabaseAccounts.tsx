import { useEffect, useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import type {
  DbAccountListResponse,
  DbInviteCode,
  DbInvitesResponse,
  DbRegistrationPolicyResponse,
} from '../types';
import { routeHref, encodePath } from '../router';
import type { Route } from '../router';
import { isAdminRole, useCapability, useSession } from '../session';
import { fmtDateTime, fmtNumber, fmtRelative, initials, text } from '../format';
import { Icon } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { useToast } from '../components/Toast';
import {
  Card,
  CopyButton,
  EmptyState,
  ErrorState,
  Field,
  InlineAlert,
  Pagination,
  Pill,
  SkeletonRows,
} from '../components/ui';
import { DatabaseAccountDetail } from './DatabaseCasefile';

type StatusTone = 'ok' | 'warn' | 'danger' | 'info' | 'muted' | 'gold' | 'violet';

function statusTone(status: string): StatusTone {
  switch (status) {
    case 'active':
      return 'ok';
    case 'invited':
      return 'info';
    case 'suspended':
      return 'warn';
    case 'disabled':
    case 'deleted':
      return 'danger';
    default:
      return 'muted';
  }
}

const STATUS_VALUES = ['', 'active', 'invited', 'suspended', 'disabled', 'deleted'] as const;

export function DatabaseAccountsPage({ route }: { route: Route }) {
  const id = route.path[0] ?? '';
  if (id) return <DatabaseAccountDetail id={id} />;
  return <DatabaseAccountList />;
}

/* ================================================================== */
/* List                                                                */
/* ================================================================== */

function DatabaseAccountList() {
  const { user, capabilityMeta } = useSession();
  const admin = isAdminRole(user.role);
  const { feature: statusFeature } = useCapability('account_status_management');
  const { feature: creationFeature } = useCapability('account_creation');
  const toast = useToast();
  const [query, setQuery] = useState('');
  const debouncedQuery = useDebounced(query.trim(), 300);
  const [status, setStatus] = useState('');
  const [offset, setOffset] = useState(0);
  const [limit, setLimit] = useState(25);
  const [inviteOpen, setInviteOpen] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);

  useEffect(() => {
    setOffset(0);
  }, [debouncedQuery, status, limit]);

  const state = useAsync<DbAccountListResponse>(async (signal) => {
    const params = new URLSearchParams();
    params.set('limit', String(limit));
    params.set('offset', String(offset));
    if (debouncedQuery) params.set('q', debouncedQuery);
    if (status) params.set('status', status);
    return api<DbAccountListResponse>(`/api/accounts?${params.toString()}`, { signal });
  }, [debouncedQuery, status, offset, limit]);

  const accessState = useAsync<{ invites: DbInvitesResponse; policy: DbRegistrationPolicyResponse }>(async (signal) => {
    const [invites, policy] = await Promise.all([
      api<DbInvitesResponse>('/api/accounts/invites', { signal }),
      api<DbRegistrationPolicyResponse>('/api/accounts/registration-policy', { signal }),
    ]);
    return { invites, policy };
  }, []);

  const data = state.data;
  const accounts = data?.accounts ?? [];
  const invites: DbInviteCode[] = accessState.data?.invites?.invites ?? [];
  const policy = accessState.data?.policy?.policy ?? null;
  const apiConfigured = data?.account_api_configured ?? capabilityMeta?.account_api_configured ?? false;
  const canMutate = admin && statusFeature?.status === 'implemented';
  const canCreate = admin && apiConfigured && creationFeature?.status === 'implemented';
  const protectedCount = data?.protected_accounts?.length ?? accounts.filter((a) => a.protected).length;

  return (
    <div className="players-page pl-index">
      <header className="players-head">
        <div className="players-head-main">
          <div className="pl-eyebrow">Database mode · PostgreSQL account directory</div>
          <h1 className="players-title">Players</h1>
          <p className="players-sub">
            Registered accounts and live online sessions, read from the game database. Open an account to inspect its casefile — progression,
            roster, inventory, mailbox and account history.
          </p>
        </div>
        <div className="players-head-actions">
          {apiConfigured ? (
            <Pill tone="ok" dot title="The loopback server account API is configured for this Blueprint process">
              Account API configured
            </Pill>
          ) : (
            <Pill tone="warn" dot title="Account changes are unavailable until the server account API is configured">
              Account API unavailable
            </Pill>
          )}
          {protectedCount > 0 ? (
            <Pill tone="muted" icon="lock" title="Protected accounts cannot be moderated, session-revoked or credential-reset by Blueprint">
              {fmtNumber(protectedCount, true)} protected
            </Pill>
          ) : null}
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => setCreateOpen(true)}
            disabled={!canCreate}
            title={
              !admin
                ? 'Creating accounts requires an owner or admin role.'
                : !apiConfigured
                  ? 'Account API service token is not configured; account creation is unavailable.'
                  : creationFeature?.status !== 'implemented'
                    ? `Account creation capability is ${creationFeature?.status || 'unavailable'}.`
                    : 'Create an account via the server account API'
            }
          >
            <Icon name="userPlus" size={15} />
            Create account
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => setInviteOpen(true)}
            disabled={!canMutate}
            title={
              !admin
                ? 'Creating invite codes requires an owner or admin role.'
                : !canMutate
                  ? 'Account API service token is not configured; account changes are unavailable.'
                  : 'Create a one-time invite code via the server account API'
            }
          >
            <Icon name="key" size={15} />
            Create invite
          </button>
          <button type="button" className="btn btn-sm" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={15} />
            {state.loading && data ? 'Refreshing…' : 'Refresh'}
          </button>
        </div>
      </header>

      <Card flush className="pl-panel">
        <div className="pl-controls">
          <div className="pl-search-row">
            <label className="sr-only" htmlFor="db-accounts-search">
              Search database accounts
            </label>
            <div className="search-input search-input-lg pl-search">
              <Icon name="search" size={16} />
              <input
                id="db-accounts-search"
                className="input"
                type="search"
                placeholder="Search display name, account ID, status or role ID…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                autoComplete="off"
                spellCheck={false}
              />
              {query ? (
                <button type="button" className="search-clear" onClick={() => setQuery('')} aria-label="Clear search">
                  <Icon name="close" size={13} />
                </button>
              ) : null}
            </div>
            <div className="pl-status" role="group" aria-label="Filter accounts by status">
              <span className="pl-filter-label">Status</span>
              <select className="select select-sm" value={status} onChange={(e) => setStatus(e.target.value)} aria-label="Account status filter">
                <option value="">All statuses</option>
                {STATUS_VALUES.filter(Boolean).map((s) => (
                  <option key={s} value={s}>
                    {s}
                  </option>
                ))}
              </select>
            </div>
            {data ? (
              <div className="pl-count">
                <span className="pl-count-value">{fmtNumber(data.total, true)}</span>
                <span className="pl-count-label">accounts</span>
              </div>
            ) : null}
          </div>
          {!apiConfigured ? (
            <InlineAlert tone="warn" compact icon="ban" title="Account changes are unavailable">
              The server account API URL or scoped service token is not configured. Casefiles remain readable; status, session, credential and invite
              changes are unavailable until the server API is configured.
            </InlineAlert>
          ) : (
            <div className="pl-aggregate-note">
              <Icon name="info" size={14} />
              Reads are least-privilege and read-only. Account status, session, credential and invite changes are handled by the server account API;
              Blueprint never writes game data directly.
            </div>
          )}
        </div>

        {state.error && !data ? (
          <div className="pad">
            <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load player accounts" />
          </div>
        ) : state.loading && !data ? (
          <div className="pad">
            <SkeletonRows rows={8} />
          </div>
        ) : accounts.length === 0 ? (
          <div className="pad">
            <EmptyState
              icon="users"
              title={debouncedQuery || status ? 'No accounts match these filters' : 'No accounts registered yet'}
              hint={
                debouncedQuery || status
                  ? 'Clear the search or status filter to see every registered account.'
                  : 'Registered accounts appear here once the game server creates them.'
              }
            />
          </div>
        ) : (
          <>
            {state.error ? (
              <div className="pad-x">
                <InlineAlert tone="warn" compact>
                  Refresh failed: {state.error.message}
                </InlineAlert>
              </div>
            ) : null}
            <div className="table-wrap pl-table-wrap">
              <table className="table table-hover players-table">
                <thead>
                  <tr>
                    <th scope="col">Account</th>
                    <th scope="col">Status</th>
                    <th scope="col" className="num">Role ID</th>
                    <th scope="col" className="num">State rev</th>
                    <th scope="col" className="num">Sessions</th>
                    <th scope="col">Created</th>
                    <th scope="col">Updated</th>
                    <th scope="col" />
                  </tr>
                </thead>
                <tbody>
                  {accounts.map((a) => {
                    const href = routeHref(`players/${encodePath(a.account_id)}`);
                    return (
                      <tr key={a.account_id}>
                        <td>
                          <span className="pl-id">
                            <a className="pl-avatar" href={href} tabIndex={-1} aria-hidden="true">
                              {initials(a.username_display || a.account)}
                            </a>
                            <span className="pl-id-text">
                              <a className="row-link pl-account" href={href}>
                                {a.username_display || a.account}
                              </a>
                              <span className="pl-id-sub">
                                <span className="mono" title="Account UUID">
                                  {a.account_id}
                                </span>
                                {a.existing_account ? <span className="mono"> · existing</span> : null}
                              </span>
                            </span>
                          </span>
                        </td>
                        <td>
                          <span className="pill-row">
                            <Pill tone={statusTone(a.status)} dot>
                              {a.status || 'unknown'}
                            </Pill>
                            {a.protected ? (
                              <Pill tone="muted" icon="lock" title={a.mutation_gate || 'Blueprint refuses status, session and credential mutations for this protected account'}>
                                Protected
                              </Pill>
                            ) : null}
                          </span>
                        </td>
                        <td className="num mono">{a.role_id ?? '—'}</td>
                        <td className="num mono">{a.state_rev ?? '—'}</td>
                        <td className="num">
                          <Pill tone={a.online ? 'ok' : 'muted'} dot>
                            {fmtNumber(a.online_sessions, true)}
                          </Pill>
                        </td>
                        <td className="nowrap" title={a.created_at_ms ? fmtDateTime(a.created_at_ms) : undefined}>
                          {a.created_at_ms ? fmtRelative(a.created_at_ms) : '—'}
                        </td>
                        <td className="nowrap" title={a.updated_at_ms ? fmtDateTime(a.updated_at_ms) : undefined}>
                          {a.updated_at_ms ? fmtRelative(a.updated_at_ms) : '—'}
                        </td>
                        <td>
                          <a className="btn btn-sm btn-ghost" href={href}>
                            Open casefile
                          </a>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <Pagination
              offset={offset}
              limit={limit}
              total={data?.total ?? 0}
              onOffset={setOffset}
              onLimit={setLimit}
              limits={[25, 50, 100]}
              busy={state.loading}
            />
          </>
        )}
      </Card>

      <Card
        title="Registration policy and invite history"
        eyebrow="Read-only access views"
        actions={
          <Pill tone={policy ? 'info' : 'muted'} dot>
            {policy ? `policy: ${policy.policy}` : 'policy unavailable'}
          </Pill>
        }
      >
        <div className="stack">
          <InlineAlert tone="info" compact title="Read-only access policy">
            Registration policy and invite metadata are read-only. Invite code hashes are never exposed; creating invites and changing policy remain
            server-owned.
            {policy?.updated_by ? ` Last updated by ${policy.updated_by}${policy.updated_at_ms ? ` at ${fmtDateTime(policy.updated_at_ms)}` : ''}.` : ''}
          </InlineAlert>
          {accessState.error ? (
            <InlineAlert tone="warn" compact>
              Access policy read failed: {accessState.error.message}
            </InlineAlert>
          ) : invites.length === 0 ? (
            <EmptyState compact icon="key" title="No invite codes recorded" hint="Invite history will appear here once the server creates invite codes." />
          ) : (
            <div className="table-wrap">
              <table className="table table-compact">
                <thead>
                  <tr>
                    <th scope="col">Invite</th>
                    <th scope="col" className="num">Uses</th>
                    <th scope="col">Created by</th>
                    <th scope="col">Created</th>
                    <th scope="col">Expires</th>
                    <th scope="col">Status</th>
                    <th scope="col">Note</th>
                  </tr>
                </thead>
                <tbody>
                  {invites.map((inv) => (
                    <tr key={inv.invite_id}>
                      <td className="mono">{inv.invite_id}</td>
                      <td className="num mono">
                        {inv.uses}/{inv.max_uses}
                      </td>
                      <td>{inv.created_by}</td>
                      <td>{inv.created_at_ms ? fmtDateTime(inv.created_at_ms) : '—'}</td>
                      <td>{inv.expires_at_ms ? fmtDateTime(inv.expires_at_ms) : 'Never'}</td>
                      <td>
                        <Pill tone={inv.disabled_at_ms ? 'danger' : 'ok'} dot>
                          {inv.disabled_at_ms ? 'disabled' : 'active'}
                        </Pill>
                      </td>
                      <td>{inv.note || '—'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          <details className="disclosure">
            <summary>Technical details</summary>
            <dl className="kv kv-compact">
              <div className="kv-row">
                <dt>Account directory</dt>
                <dd className="mono">game.v_account_summary</dd>
              </div>
              <div className="kv-row">
                <dt>Online sessions</dt>
                <dd className="mono">ops.v_online_sessions</dd>
              </div>
              <div className="kv-row">
                <dt>Invite history</dt>
                <dd className="mono">access.v_invite_codes (code_hash never exposed)</dd>
              </div>
              <div className="kv-row">
                <dt>Registration policy</dt>
                <dd className="mono">access.v_registration_settings</dd>
              </div>
              <div className="kv-row">
                <dt>Persistence boundary</dt>
                <dd>Blueprint holds read-only grants on game views; account mutations are proxied to the server account API.</dd>
              </div>
            </dl>
          </details>
        </div>
      </Card>

      <AccountDialog
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        canMutate={canCreate}
        onDone={() => {
          state.reload(true);
          accessState.reload(true);
          toast.push('The server account API accepted the account creation request.', 'ok', 'Account created');
        }}
      />

      <InviteDialog
        open={inviteOpen}
        onClose={() => setInviteOpen(false)}
        canMutate={canMutate}
        onDone={() => {
          state.reload(true);
          accessState.reload(true);
          toast.push('Invite code was created via the server account API.', 'ok', 'Invite created');
        }}
      />
    </div>
  );
}

/* ================================================================== */
/* Account creation dialog                                             */
/* ================================================================== */

function newIdempotencyKey(): string {
  try {
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  } catch {
    /* fall through */
  }
  return `bp-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function optText(value: unknown, fallback: string): string {
  const s = text(value).trim();
  return s || fallback;
}

interface AccountCreateResult {
  account_id: string;
  username: string;
  display_name: string;
  status: string;
  idempotent_replay: boolean;
}

function AccountDialog({
  open,
  onClose,
  canMutate,
  onDone,
}: {
  open: boolean;
  onClose: () => void;
  canMutate: boolean;
  onDone: () => void;
}) {
  const [username, setUsername] = useState('');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [inviteCode, setInviteCode] = useState('');
  const [idempotencyKey, setIdempotencyKey] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<AccountCreateResult | null>(null);

  useEffect(() => {
    if (open) {
      setError(null);
      setBusy(false);
      setResult(null);
      setUsername('');
      setDisplayName('');
      setPassword('');
      setInviteCode('');
      setIdempotencyKey(newIdempotencyKey());
    } else {
      setPassword('');
    }
  }, [open]);

  const submit = async (confirm: string) => {
    setBusy(true);
    setError(null);
    try {
      const body: Record<string, unknown> = {
        confirm,
        username: username.trim(),
        password,
      };
      if (displayName.trim()) body.display_name = displayName.trim();
      if (inviteCode.trim()) body.invite_code = inviteCode.trim();
      const key = idempotencyKey.trim() || newIdempotencyKey();
      body.idempotency_key = key;
      const resp = await api<{ result?: Record<string, unknown> }>('/api/accounts', { method: 'POST', body });
      const r = resp.result ?? {};
      setBusy(false);
      setResult({
        account_id: optText(r.account_id ?? r.id, '—'),
        username: optText(r.username ?? r.username_norm, username.trim()),
        display_name: optText(r.display_name, displayName.trim() || '—'),
        status: optText(r.status, 'created'),
        idempotent_replay: r.idempotent_replay === true,
      });
      onDone();
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  if (result) {
    return (
      <Modal
        open={open}
        onClose={onClose}
        title="Account created"
        eyebrow="Server account API"
        size="md"
        footer={
          <button type="button" className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        }
      >
        <div className="stack">
          <InlineAlert
            tone={result.idempotent_replay ? 'info' : 'ok'}
            compact
            icon={result.idempotent_replay ? 'info' : 'check'}
            title={result.idempotent_replay ? 'Existing account returned (idempotent replay)' : 'Account created'}
          >
            The server account API accepted the request. The password was sent only to the server and is never stored, shown or logged by Blueprint.
          </InlineAlert>
          <dl className="kv kv-compact">
            <div className="kv-row">
              <dt>Account ID</dt>
              <dd className="mono break-all">
                {result.account_id}
                {result.account_id !== '—' ? (
                  <>
                    {' '}
                    <CopyButton value={result.account_id} label="account ID" />
                  </>
                ) : null}
              </dd>
            </div>
            <div className="kv-row">
              <dt>Username</dt>
              <dd className="mono">{result.username}</dd>
            </div>
            <div className="kv-row">
              <dt>Display name</dt>
              <dd>{result.display_name}</dd>
            </div>
            <div className="kv-row">
              <dt>Status</dt>
              <dd>
                <Pill tone={statusTone(result.status)} dot>
                  {result.status}
                </Pill>
              </dd>
            </div>
          </dl>
        </div>
      </Modal>
    );
  }

  return (
    <ConfirmDialog
      open={open}
      title="Create account"
      eyebrow="Server account API"
      confirmWord="CREATE ACCOUNT"
      confirmLabel="Create account"
      busy={busy}
      error={error}
      disabled={!canMutate}
      disabledNote="Account creation is unavailable without a configured server account API URL, scoped service token and the account_creation capability."
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit('CREATE ACCOUNT')}
      size="md"
    >
      <p>
        Creates a game account through the server account API. Blueprint never writes game tables directly; the password is forwarded only to the server
        and is never stored, shown or logged here.
      </p>
      <Field label="Username" htmlFor="account-create-username" hint="1–128 characters. Required.">
        <input
          id="account-create-username"
          className="input"
          type="text"
          value={username}
          onChange={(e) => setUsername(e.target.value)}
          maxLength={128}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          disabled={busy}
        />
      </Field>
      <Field label="Display name (optional)" htmlFor="account-create-display" hint="At most 128 characters. Defaults to the username.">
        <input
          id="account-create-display"
          className="input"
          type="text"
          value={displayName}
          onChange={(e) => setDisplayName(e.target.value)}
          maxLength={128}
          autoComplete="off"
          disabled={busy}
        />
      </Field>
      <Field label="Password" htmlFor="account-create-password" hint="Sent only to the server account API; never stored, shown or logged by Blueprint.">
        <input
          id="account-create-password"
          className="input"
          type="password"
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          maxLength={512}
          autoComplete="new-password"
          disabled={busy}
        />
      </Field>
      <Field label="Invite code (optional)" htmlFor="account-create-invite" hint="Use a one-time inv_ code when registration requires an invite.">
        <input
          id="account-create-invite"
          className="input mono"
          type="text"
          value={inviteCode}
          onChange={(e) => setInviteCode(e.target.value)}
          maxLength={512}
          autoComplete="off"
          spellCheck={false}
          disabled={busy}
        />
      </Field>
      <Field label="Idempotency key (optional)" htmlFor="account-create-idem" hint="Forwarded as Idempotency-Key; generated automatically for this dialog.">
        <input
          id="account-create-idem"
          className="input mono"
          type="text"
          value={idempotencyKey}
          onChange={(e) => setIdempotencyKey(e.target.value)}
          maxLength={128}
          autoComplete="off"
          spellCheck={false}
          disabled={busy}
        />
      </Field>
    </ConfirmDialog>
  );
}

/* ================================================================== */
/* Invite creation dialog                                              */
/* ================================================================== */

function InviteDialog({
  open,
  onClose,
  canMutate,
  onDone,
}: {
  open: boolean;
  onClose: () => void;
  canMutate: boolean;
  onDone: () => void;
}) {
  const [maxUses, setMaxUses] = useState('1');
  const [expires, setExpires] = useState('86400');
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<{ code: string; invite_id: string; max_uses: unknown; expires_at: unknown } | null>(null);

  useEffect(() => {
    if (!open) {
      setError(null);
      setBusy(false);
      setResult(null);
      setNote('');
      setMaxUses('1');
      setExpires('86400');
    }
  }, [open]);

  const submit = async (confirm: string) => {
    setBusy(true);
    setError(null);
    try {
      const uses = Number(maxUses);
      const secs = Number(expires);
      const body: Record<string, unknown> = { confirm };
      if (Number.isFinite(uses) && uses > 0) body.max_uses = Math.floor(uses);
      if (Number.isFinite(secs) && secs > 0) body.expires_in_seconds = Math.floor(secs);
      if (note.trim()) body.note = note.trim();
      const resp = await api<{ result?: Record<string, unknown> }>('/api/accounts/invites', { method: 'POST', body });
      setBusy(false);
      const r = resp.result ?? {};
      setResult({
        code: typeof r.code === 'string' ? r.code : '',
        invite_id: text(r.invite_id),
        max_uses: r.max_uses,
        expires_at: r.expires_at,
      });
      onDone();
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  if (result) {
    return (
      <Modal
        open={open}
        onClose={onClose}
        title="Invite code created"
        eyebrow="Shown once"
        size="md"
        footer={
          <button type="button" className="btn btn-primary" onClick={onClose}>
            I have copied it
          </button>
        }
      >
        <div className="stack">
          <InlineAlert tone="warn" compact icon="key" title="One-time invite code">
            Invite {result.invite_id} · max uses {text(result.max_uses)}. Copy this code now — it is never logged, audited or shown again.
          </InlineAlert>
          <div className="pill-row">
            <span className="mono">{result.code || '—'}</span>
            {result.code ? <CopyButton value={result.code} label="invite code" /> : null}
          </div>
        </div>
      </Modal>
    );
  }

  return (
    <ConfirmDialog
      open={open}
      title="Create invite code"
      eyebrow="Server account API"
      confirmWord="CREATE INVITE CODE"
      confirmLabel="Create invite"
      busy={busy}
      error={error}
      disabled={!canMutate}
      disabledNote="Account changes are unavailable without a configured server account API URL and scoped service token."
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit('CREATE INVITE CODE')}
      size="md"
    >
      <p>
        Creates a one-time invite code through the server account API. The raw <span className="mono">tinv_…</span> code is returned once.
      </p>
      <Field label="Max uses" htmlFor="invite-max-uses" hint="1–10000; defaults to 1.">
        <input
          id="invite-max-uses"
          className="input mono"
          type="number"
          min={1}
          max={10000}
          value={maxUses}
          onChange={(e) => setMaxUses(e.target.value)}
        />
      </Field>
      <Field label="Expires in (seconds)" htmlFor="invite-expires" hint="1–31536000 seconds; leave blank for no expiry.">
        <input
          id="invite-expires"
          className="input mono"
          type="number"
          min={1}
          max={31536000}
          value={expires}
          onChange={(e) => setExpires(e.target.value)}
        />
      </Field>
      <Field label="Note (optional)" htmlFor="invite-note" hint="Stored with the invite record; at most 500 characters.">
        <input
          id="invite-note"
          className="input"
          type="text"
          maxLength={500}
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      </Field>
    </ConfirmDialog>
  );
}
