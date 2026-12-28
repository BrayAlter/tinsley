import { useEffect, useState } from 'react';
import { api, toApiError } from '../api';
import { useAsync, useDebounced } from '../hooks';
import type {
  DbAccountDetail,
  DbAccountListResponse,
  DbDossier,
  DbInviteCode,
  DbInvitesResponse,
  DbMailClaim,
  DbOnlineSession,
  DbRegistrationPolicyResponse,
  DbSnapshotMetadata,
} from '../types';
import { routeHref, encodePath } from '../router';
import type { Route } from '../router';
import { isAdminRole, useCapability, useSession } from '../session';
import { fmtDateTime, fmtNumber, fmtRelative, text } from '../format';
import { Icon } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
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
  const { user } = useSession();
  const admin = isAdminRole(user.role);
  const { feature: statusFeature } = useCapability('account_status_management');
  const canMutate = admin && statusFeature?.status === 'implemented';
  const toast = useToast();
  const [query, setQuery] = useState('');
  const debouncedQuery = useDebounced(query.trim(), 300);
  const [status, setStatus] = useState('');
  const [offset, setOffset] = useState(0);
  const [limit, setLimit] = useState(25);
  const [inviteOpen, setInviteOpen] = useState(false);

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

  return (
    <div className="players-page pl-index">
      <header className="players-head">
        <div className="players-head-main">
          <div className="pl-eyebrow">Database mode · PostgreSQL account directory</div>
          <h1 className="players-title">Players</h1>
          <p className="players-sub">
            Accounts are read from <span className="mono">game.v_account_summary</span> with online sessions from{' '}
            <span className="mono">ops.v_online_sessions</span>. Local save files are never read in database mode.
          </p>
        </div>
        <div className="players-head-actions">
          {data?.account_api_configured ? (
            <Pill tone="ok" dot title="Loopback server account API is configured for this Blueprint process">
              Account API configured
            </Pill>
          ) : (
            <Pill tone="warn" dot title="Account mutations fail closed with 503 DB_MODE_UNAVAILABLE">
              Account API unavailable
            </Pill>
          )}
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => setInviteOpen(true)}
            disabled={!canMutate}
            title={
              !admin
                ? 'Creating invite codes requires an owner or admin role.'
                : !canMutate
                  ? 'Account API service token is not configured; mutations fail closed.'
                  : 'Create a one-time invite code via the server account API'
            }
          >
            <Icon name="userPlus" size={15} />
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
          {!data?.account_api_configured ? (
            <InlineAlert tone="warn" compact icon="ban" title="Account mutations fail closed">
              Server account API URL or scoped service token is not configured. Reads remain available; status, session, credential and invite
              mutations return <span className="mono">503 DB_MODE_UNAVAILABLE</span>.
            </InlineAlert>
          ) : (
            <div className="pl-aggregate-note">
              <Icon name="info" size={14} />
              Reads come from least-privilege views. Account status, session, credential and invite mutations are proxied to the loopback server
              account API; Blueprint never writes <span className="mono">game</span> tables directly.
            </div>
          )}
        </div>

        {state.error && !data ? (
          <div className="pad">
            <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load database accounts" />
          </div>
        ) : state.loading && !data ? (
          <div className="pad">
            <SkeletonRows rows={8} />
          </div>
        ) : accounts.length === 0 ? (
          <div className="pad">
            <EmptyState
              icon="users"
              title={debouncedQuery || status ? 'No accounts match these filters' : 'No accounts in the database'}
              hint={
                debouncedQuery || status
                  ? 'Clear the search or status filter to see every account in game.v_account_summary.'
                  : 'Registered accounts will appear here once the game server creates them.'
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
                  {accounts.map((a) => (
                    <tr key={a.account_id}>
                      <td>
                        <span className="pl-id">
                          <span className="pl-id-text">
                            <a className="row-link pl-account" href={routeHref(`players/${encodePath(a.account_id)}`)}>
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
                        <Pill tone={statusTone(a.status)} dot>
                          {a.status || 'unknown'}
                        </Pill>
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
                        <a className="btn btn-sm btn-ghost" href={routeHref(`players/${encodePath(a.account_id)}`)}>
                          Open dossier
                        </a>
                      </td>
                    </tr>
                  ))}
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
        eyebrow="access.v_registration_settings · access.v_invite_codes"
        actions={
          <Pill tone={policy ? 'info' : 'muted'} dot>
            {policy ? `policy: ${policy.policy}` : 'policy unavailable'}
          </Pill>
        }
      >
        <div className="stack">
          <InlineAlert tone="info" compact title="Read-only access policy views">
            Registration policy and invite metadata are read from migration 0006 views. Invite code hashes are never exposed; creating invites and
            changing policy remain server-owned.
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
        </div>
      </Card>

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
/* Detail + dossier                                                    */
/* ================================================================== */

type DetailAction = 'suspend' | 'restore' | 'disable' | 'delete';

function DatabaseAccountDetail({ id }: { id: string }) {
  const { user } = useSession();
  const admin = isAdminRole(user.role);
  const { feature: statusFeature } = useCapability('account_status_management');
  const canMutate = admin && statusFeature?.status === 'implemented';
  const toast = useToast();
  const [actionDialog, setActionDialog] = useState<DetailAction | null>(null);
  const [revokeOpen, setRevokeOpen] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [secretResult, setSecretResult] = useState<{ title: string; label: string; value: string; note: string } | null>(null);
  const [reason, setReason] = useState('');
  const [resetExpires, setResetExpires] = useState('600');
  const [resetMustChange, setResetMustChange] = useState(true);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  const state = useAsync<{ detail: DbAccountDetail; dossier: DbDossier }>(async (signal) => {
    const [detail, dossier] = await Promise.all([
      api<DbAccountDetail>(`/api/accounts/${encodePath(id)}`, { signal }),
      api<DbDossier>(`/api/players/${encodePath(id)}`, { signal }),
    ]);
    return { detail, dossier };
  }, [id]);

  const detail = state.data?.detail ?? null;
  const dossier = state.data?.dossier ?? null;

  useEffect(() => {
    setActionDialog(null);
    setRevokeOpen(false);
    setResetOpen(false);
    setReason('');
    setActionError(null);
  }, [id]);

  const runStatus = async (action: DetailAction, confirm: string) => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      await api(`/api/accounts/${encodePath(detail.account_id)}/status`, {
        method: 'POST',
        body: { action, confirm, reason: reason.trim() || undefined },
      });
      setBusy(false);
      setActionDialog(null);
      setReason('');
      toast.push(`Account status action “${action}” was accepted by the server account API.`, 'ok', 'Account updated');
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  const runRevoke = async () => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      await api(`/api/accounts/${encodePath(detail.account_id)}/sessions/revoke`, {
        method: 'POST',
        body: { confirm: 'REVOKE SESSIONS' },
      });
      setBusy(false);
      setRevokeOpen(false);
      toast.push('Active sessions were revoked by the server account API.', 'ok', 'Sessions revoked');
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  const runReset = async () => {
    if (!detail) return;
    setBusy(true);
    setActionError(null);
    try {
      const expires = Number(resetExpires);
      const body: Record<string, unknown> = {
        confirm: 'RESET CREDENTIAL',
        must_change: resetMustChange,
      };
      if (Number.isFinite(expires) && expires > 0) body.expires_in_seconds = Math.floor(expires);
      const resp = await api<{ result?: Record<string, unknown> }>(`/api/accounts/${encodePath(detail.account_id)}/credential-reset`, {
        method: 'POST',
        body,
      });
      setBusy(false);
      setResetOpen(false);
      const result = resp.result ?? {};
      const ticket = typeof result.ticket === 'string' ? result.ticket : '';
      setSecretResult({
        title: 'Enrollment ticket shown once',
        label: 'one-time enrollment ticket',
        value: ticket,
        note: `Ticket ID ${text(result.ticket_id)} · sessions revoked ${text(result.sessions_revoked ?? 0)}. Copy this ticket now — it is never logged, audited or shown again.`,
      });
      state.reload(true);
    } catch (err) {
      setActionError(toApiError(err).message);
      setBusy(false);
    }
  };

  if (state.loading && !state.data) {
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">Loading account…</h1>
          </div>
        </header>
        <div className="card">
          <SkeletonRows rows={10} />
        </div>
      </div>
    );
  }

  if (!detail) {
    return (
      <div className="players-page players-dossier-page">
        <header className="dossier-head dossier-head-loading">
          <div className="dossier-head-main">
            <a className="dossier-back" href={routeHref('players')}>
              <Icon name="arrowLeft" size={14} /> All players
            </a>
            <h1 className="dossier-title dossier-title-inline">{id}</h1>
          </div>
        </header>
        {state.error?.status === 404 ? (
          <div className="card">
            <EmptyState
              icon="user"
              title="Account not found"
              hint="No account matched this UUID or display name in game.v_account_summary."
              action={
                <a className="btn btn-primary" href={routeHref('players')}>
                  Back to players
                </a>
              }
            />
          </div>
        ) : (
          <ErrorState error={state.error} onRetry={() => state.reload(false)} title={`Could not load ${id}`} />
        )}
      </div>
    );
  }

  const mail = dossier?.mail;
  const gameplay = dossier?.gameplay;
  const snapshots = dossier?.account_snapshots;
  const characters = dossier?.characters ?? [];
  const roster = dossier?.roster ?? [];
  const walletRows = dossier?.wallet ?? [];
  const inventoryRows = dossier?.inventory ?? [];
  const snapshotItems: DbSnapshotMetadata[] = snapshots?.items ?? [];
  const sessions: DbOnlineSession[] = detail.online_sessions_detail ?? [];
  const auditRows = detail.recent_admin_audit ?? [];
  const adminMails = mail?.admin_mails ?? [];
  const claims: DbMailClaim[] = mail?.claims ?? [];
  const welcome = mail?.welcome_deliveries ?? [];

  const actionMeta: Record<DetailAction, { title: string; description: string; tone: 'danger' | 'default'; label: string }> = {
    suspend: { title: 'Suspend account', description: 'Suspends sign-in and gameplay for this account through the server account API.', tone: 'danger', label: 'Suspend account' },
    restore: { title: 'Restore account', description: 'Restores an invited, suspended or disabled account to active status through the server account API.', tone: 'default', label: 'Restore account' },
    disable: { title: 'Disable account', description: 'Disables this account through the server account API until an operator restores it.', tone: 'danger', label: 'Disable account' },
    delete: { title: 'Delete account', description: 'Marks the account deleted through the server account API. This is a destructive moderation action.', tone: 'danger', label: 'Delete account' },
  };

  return (
    <div className="players-page players-dossier-page">
      <header className="dossier-head">
        <div className="dossier-head-main">
          <a className="dossier-back" href={routeHref('players')}>
            <Icon name="arrowLeft" size={14} /> All players
          </a>
          <div className="pl-eyebrow">Database mode · account dossier</div>
          <h1 className="dossier-title dossier-title-inline">{detail.account}</h1>
          <div className="pill-row">
            <Pill tone={statusTone(detail.status)} dot>
              {detail.status}
            </Pill>
            <Pill tone={detail.online ? 'ok' : 'muted'} dot>
              {detail.online ? 'Online' : 'Offline'}
            </Pill>
            <Pill tone="muted" mono title="Account UUID">
              {detail.account_id}
            </Pill>
            <Pill tone="muted" mono>Role ID {text(detail.role_id)}</Pill>
            <Pill tone="muted" mono>State rev {text(detail.state_rev)}</Pill>
          </div>
        </div>
        <div className="players-head-actions">
          <button type="button" className="btn btn-sm" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={15} />
            {state.loading ? 'Refreshing…' : 'Refresh'}
          </button>
        </div>
      </header>

      {state.error ? (
        <InlineAlert tone="warn" compact title="Refresh failed — showing the last successful account state">
          {state.error.message}
        </InlineAlert>
      ) : null}

      <div className="stack-lg">
        <Card
          title="Identity and access"
          eyebrow="game.v_account_summary · ops.v_online_sessions"
          actions={
            <span className="pill-row">
              <Pill tone={detail.account_class === 'player' ? 'ok' : 'muted'} title={detail.account_class_basis || 'Heuristic account class'}>
                {detail.account_class || 'unclassified'} (heuristic)
              </Pill>
              <Pill tone="muted" mono>existing_account {String(detail.existing_account)}</Pill>
            </span>
          }
        >
          <div className="stack">
            <div className="pill-row">
              <Pill tone="muted" icon="user">Account ID</Pill>
              <span className="mono">{detail.account_id}</span>
              <CopyButton value={detail.account_id} label="account ID" />
            </div>
            <div className="table-wrap">
              <table className="table table-compact">
                <thead>
                  <tr>
                    <th scope="col">Created</th>
                    <th scope="col">Updated</th>
                    <th scope="col">Role ID</th>
                    <th scope="col">State revision</th>
                    <th scope="col">Account class basis</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td title={detail.created_at_ms ? fmtDateTime(detail.created_at_ms) : undefined}>
                      {detail.created_at_ms ? fmtDateTime(detail.created_at_ms) : '—'}
                    </td>
                    <td title={detail.updated_at_ms ? fmtDateTime(detail.updated_at_ms) : undefined}>
                      {detail.updated_at_ms ? fmtDateTime(detail.updated_at_ms) : '—'}
                    </td>
                    <td className="mono">{text(detail.role_id)}</td>
                    <td className="mono">{text(detail.state_rev)}</td>
                    <td>{detail.account_class_basis || '—'}</td>
                  </tr>
                </tbody>
              </table>
            </div>
            <InlineAlert tone="info" compact title="Persistence boundary">
              {(detail.persistence?.read_views as string[] | undefined)?.join(', ') || 'game.v_account_summary, ops.v_online_sessions, admin.audit_log'}.
              Blueprint never writes <span className="mono">game</span> tables.
            </InlineAlert>
          </div>
        </Card>

        <Card
          title="Account administration"
          eyebrow="Server-owned mutations via loopback account API"
          actions={
            admin ? (
              <Pill tone={canMutate ? 'ok' : 'warn'} dot>
                {canMutate ? 'Account API configured' : 'Mutations fail closed'}
              </Pill>
            ) : (
              <Pill tone="muted" icon="lock">Owner or admin required</Pill>
            )
          }
        >
          <div className="stack">
            {!canMutate ? (
              <InlineAlert tone="warn" compact icon="ban" title="Account mutations are unavailable">
                {!admin
                  ? 'Only owner and admin roles can moderate accounts.'
                  : 'The server account API URL and scoped service token are not configured. Every mutation fails closed with 503 DB_MODE_UNAVAILABLE.'}
              </InlineAlert>
            ) : (
              <p className="muted-text">
                Every action below is proxied to the server account API with the scoped service token. Status changes require the account UUID as a
                typed confirmation; credential resets and invite codes are shown once and never logged.
              </p>
            )}
            <div className="pill-row">
              <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('suspend')} disabled={!canMutate}>
                Suspend
              </button>
              <button type="button" className="btn btn-sm" onClick={() => setActionDialog('restore')} disabled={!canMutate}>
                Restore
              </button>
              <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('disable')} disabled={!canMutate}>
                Disable
              </button>
              <button type="button" className="btn btn-sm btn-danger" onClick={() => setActionDialog('delete')} disabled={!canMutate}>
                Delete
              </button>
              <button type="button" className="btn btn-sm" onClick={() => setRevokeOpen(true)} disabled={!canMutate}>
                Revoke sessions
              </button>
              <button type="button" className="btn btn-sm" onClick={() => setResetOpen(true)} disabled={!canMutate}>
                Reset credential
              </button>
            </div>
          </div>
        </Card>

        <Card title="Online sessions" eyebrow="ops.v_online_sessions" actions={<span className="meta-stamp">{sessions.length} active</span>}>
          {sessions.length === 0 ? (
            <EmptyState compact icon="activity" title="No active sessions" hint="No unexpired online session lease is recorded for this account." />
          ) : (
            <div className="table-wrap">
              <table className="table table-compact">
                <thead>
                  <tr>
                    <th scope="col">Session</th>
                    <th scope="col">Process</th>
                    <th scope="col">Last seen</th>
                    <th scope="col">Lease expires</th>
                    <th scope="col">State</th>
                  </tr>
                </thead>
                <tbody>
                  {sessions.map((s) => (
                    <tr key={s.session_id}>
                      <td className="mono" title={`${s.session_id} · instance ${s.instance_id}`}>
                        {s.session_id.slice(0, 8)}… {s.conn_id !== null ? `· conn ${s.conn_id}` : ''}
                      </td>
                      <td>
                        {s.process_kind}
                        {s.pid !== null ? ` · PID ${s.pid}` : ''}
                      </td>
                      <td>{fmtDateTime(s.last_seen_at_ms)}</td>
                      <td>{fmtDateTime(s.lease_expires_at_ms)}</td>
                      <td>
                        <Pill tone="ok" dot>{s.state}</Pill>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>

        <Card title="Mail and Welcome dossier" eyebrow="game.v_mail_claims · game.welcome_deliveries · admin.mail_*" actions={<span className="meta-stamp">{adminMails.length} admin · {claims.length} claims · {welcome.length} welcome</span>}>
          <div className="stack">
            <h3 className="dossier-sub-title">Admin / Sparrow mail</h3>
            {adminMails.length === 0 ? (
              <p className="muted-text">No admin.mail_* rows target this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Mail</th>
                      <th scope="col">Subject</th>
                      <th scope="col">Sender</th>
                      <th scope="col">Created</th>
                      <th scope="col">Delivered</th>
                      <th scope="col">Claimed</th>
                    </tr>
                  </thead>
                  <tbody>
                    {adminMails.map((m) => (
                      <tr key={m.mail_id}>
                        <td className="mono">#{m.mail_id}</td>
                        <td>{m.subject}</td>
                        <td>{m.sender || '—'}</td>
                        <td>{m.created_at_ms ? fmtDateTime(m.created_at_ms) : '—'}</td>
                        <td>{m.delivered_at_ms ? fmtDateTime(m.delivered_at_ms) : m.delivered ? 'Yes' : '—'}</td>
                        <td>{m.claimed ? 'Yes' : '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3 className="dossier-sub-title">Mailbox claim state (game.v_mail_claims)</h3>
            {claims.length === 0 ? (
              <p className="muted-text">No mailbox claim rows are projected for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Mail</th>
                      <th scope="col">Delivered</th>
                      <th scope="col">Read</th>
                      <th scope="col">Claimed</th>
                      <th scope="col">Deleted</th>
                      <th scope="col">Welcome</th>
                      <th scope="col">Entitlement</th>
                    </tr>
                  </thead>
                  <tbody>
                    {claims.map((c) => (
                      <tr key={`${c.mail_id}-${c.account_id ?? c.account}`}>
                        <td className="mono">#{c.mail_id}</td>
                        <td>{c.delivered_at_ms ? fmtDateTime(c.delivered_at_ms) : '—'}</td>
                        <td>{c.read_at_ms ? fmtDateTime(c.read_at_ms) : '—'}</td>
                        <td>{c.claimed_at_ms ? fmtDateTime(c.claimed_at_ms) : '—'}</td>
                        <td>{c.deleted_at_ms ? fmtDateTime(c.deleted_at_ms) : '—'}</td>
                        <td>{c.welcome_mode || '—'}</td>
                        <td className="mono">{c.entitlement_key || '—'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3 className="dossier-sub-title">Welcome deliveries (game.welcome_deliveries)</h3>
            {welcome.length === 0 ? (
              <p className="muted-text">No welcome deliveries are recorded for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Mail</th>
                      <th scope="col">Mode</th>
                      <th scope="col">Entitlement</th>
                      <th scope="col">Delivered</th>
                      <th scope="col">Claimed</th>
                      <th scope="col">Expires</th>
                    </tr>
                  </thead>
                  <tbody>
                    {welcome.map((w) => (
                      <tr key={w.mail_id}>
                        <td className="mono">#{w.mail_id}</td>
                        <td>{w.mode}</td>
                        <td className="mono">{w.entitlement_key}</td>
                        <td>{w.delivered_at_ms ? fmtDateTime(w.delivered_at_ms) : '—'}</td>
                        <td>{w.claimed_at_ms ? fmtDateTime(w.claimed_at_ms) : '—'}</td>
                        <td>{w.expires_at_ms ? fmtDateTime(w.expires_at_ms) : 'No expiry'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </Card>

        <Card
          title="Gameplay, inventory and character administration"
          eyebrow="Read-only views · migration 0006"
          actions={
            <Pill tone={gameplay?.available ? 'ok' : 'warn'} dot>
              {gameplay?.available ? 'read-only' : 'unavailable'}
            </Pill>
          }
        >
          <div className="stack">
            {gameplay?.available ? (
              <InlineAlert tone="info" compact title="Read-only gameplay views">
                {gameplay.note || 'Gameplay state is read from least-privilege views; mutations remain server-owned.'}
              </InlineAlert>
            ) : (
              <InlineAlert tone="warn" compact icon="ban" title="Gameplay read models are unavailable in database mode">
                {gameplay?.reason || 'Gameplay views are not selectable for this role; local save files are never read in database mode.'}
              </InlineAlert>
            )}

            <div className="pill-row">
              <Pill tone="muted">Level {fmtNumber(dossier?.level ?? 0, true)}</Pill>
              <Pill tone="muted">Team EXP {fmtNumber(dossier?.team_exp ?? 0, true)}</Pill>
              <Pill tone="muted">Map {text(dossier?.map_id ?? 0)}</Pill>
              {dossier?.current_task_name ? <Pill tone="info">Task: {dossier.current_task_name}</Pill> : null}
              <Pill tone="muted">Roster {roster.length}</Pill>
              <Pill tone="muted">Inventory {inventoryRows.length}</Pill>
              <Pill tone="muted">Completed quests {fmtNumber(dossier?.quests?.completed_count ?? 0, true)}</Pill>
            </div>

            <h3 className="dossier-sub-title">Characters (game.v_player_characters)</h3>
            {characters.length === 0 ? (
              <p className="muted-text">No character rows are recorded for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Inst</th>
                      <th scope="col">Character</th>
                      <th scope="col" className="num">Level</th>
                      <th scope="col" className="num">Break</th>
                      <th scope="col" className="num">EXP</th>
                      <th scope="col" className="num">Motive</th>
                    </tr>
                  </thead>
                  <tbody>
                    {characters.map((c) => (
                      <tr key={c.inst_id}>
                        <td className="mono">{c.inst_id}</td>
                        <td>{c.name || `#${c.character_id}`}</td>
                        <td className="num mono">{c.level}</td>
                        <td className="num mono">{c.break_level}</td>
                        <td className="num mono">{c.exp ?? 0}</td>
                        <td className="num mono">{c.motive_uniq_id}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3 className="dossier-sub-title">Roster (game.v_player_roster)</h3>
            <p className="mono">{roster.length > 0 ? roster.join(', ') : '—'}</p>

            <h3 className="dossier-sub-title">Wallets (game.v_player_wallets)</h3>
            {walletRows.length === 0 ? (
              <p className="muted-text">No wallet balances are recorded for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Currency</th>
                      <th scope="col" className="num">Amount</th>
                    </tr>
                  </thead>
                  <tbody>
                    {walletRows.map((w) => (
                      <tr key={w.money_type}>
                        <td>
                          {w.display_name || w.name || `Money type ${w.money_type}`} <span className="mono muted-text">#{w.money_type}</span>
                        </td>
                        <td className="num mono">{fmtNumber(w.amount, true)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3 className="dossier-sub-title">Inventory (game.v_player_inventory)</h3>
            {inventoryRows.length === 0 ? (
              <p className="muted-text">No inventory stacks are recorded for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Item</th>
                      <th scope="col">Name</th>
                      <th scope="col">Category</th>
                      <th scope="col" className="num">Count</th>
                    </tr>
                  </thead>
                  <tbody>
                    {inventoryRows.slice(0, 100).map((it) => (
                      <tr key={it.item_id}>
                        <td className="mono">{it.item_id}</td>
                        <td>{it.name}</td>
                        <td>{it.category || '—'}</td>
                        <td className="num mono">{fmtNumber(it.count, true)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <h3 className="dossier-sub-title">Quest state (game.v_player_quest_states)</h3>
            <p className="muted-text">
              Current task: <span className="mono">{dossier?.current_task_name || '—'}</span> · Active quests:{' '}
              <span className="mono">{dossier?.quests?.active_quests?.length ?? 0}</span> · Completed:{' '}
              <span className="mono">{dossier?.quests?.completed_count ?? 0}</span> · Quest state rows:{' '}
              <span className="mono">{gameplay?.quest_states?.length ?? 0}</span>
            </p>

            <h3 className="dossier-sub-title">Account snapshots (game.v_account_snapshots)</h3>
            <InlineAlert tone={snapshots?.available ? 'info' : 'warn'} compact title="Snapshot metadata is read-only">
              {snapshots?.reason || 'Snapshot metadata is readable without payload; create/restore remain server-owned.'}
            </InlineAlert>
            {snapshotItems.length === 0 ? (
              <p className="muted-text">No snapshot metadata rows are recorded for this account.</p>
            ) : (
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Snapshot</th>
                      <th scope="col">Name</th>
                      <th scope="col">Source</th>
                      <th scope="col">Created</th>
                      <th scope="col">SHA-256</th>
                    </tr>
                  </thead>
                  <tbody>
                    {snapshotItems.map((s) => (
                      <tr key={s.snapshot_id}>
                        <td className="mono">{s.snapshot_id}</td>
                        <td>{s.name}</td>
                        <td>{s.source}</td>
                        <td>{s.created_at_ms ? fmtDateTime(s.created_at_ms) : '—'}</td>
                        <td className="mono" title={s.sha256}>
                          {s.sha256.slice(0, 12)}…
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}

            <p className="muted-text">
              Developer Mode direct item/wallet edits are disabled in database mode and fail closed with{' '}
              <span className="mono">503 DB_MODE_UNAVAILABLE</span>. Local save files are never read or written.
            </p>
          </div>
        </Card>

        <Card title="Recent admin audit" eyebrow="admin.audit_log" actions={<span className="meta-stamp">{auditRows.length} recent rows</span>}>
          {auditRows.length === 0 ? (
            <EmptyState compact icon="scroll" title="No admin audit rows for this account" hint="Database audit rows target the account UUID; recent local Blueprint actions appear on the Audit page." />
          ) : (
            <div className="table-wrap">
              <table className="table table-compact">
                <thead>
                  <tr>
                    <th scope="col">When</th>
                    <th scope="col">Actor</th>
                    <th scope="col">Action</th>
                    <th scope="col">Result</th>
                    <th scope="col">Detail</th>
                  </tr>
                </thead>
                <tbody>
                  {auditRows.map((a) => (
                    <tr key={String(a.id)}>
                      <td>{fmtDateTime(a.ts_ms)}</td>
                      <td className="mono">{a.actor}</td>
                      <td className="mono">{a.action}</td>
                      <td>{a.result}</td>
                      <td>
                        <DataValue value={a.detail} />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      </div>

      {(['suspend', 'restore', 'disable', 'delete'] as DetailAction[]).map((action) => {
        const meta = actionMeta[action];
        return (
          <ConfirmDialog
            key={action}
            open={actionDialog === action}
            title={meta.title}
            eyebrow="Server account API"
            tone={meta.tone}
            confirmWord={detail.account_id}
            confirmLabel={meta.label}
            busy={busy}
            error={actionError}
            disabled={!canMutate}
            disabledNote="Account mutations fail closed without a configured server account API URL and scoped service token."
            onCancel={() => {
              if (!busy) {
                setActionDialog(null);
                setActionError(null);
              }
            }}
            onConfirm={() => void runStatus(action, detail.account_id)}
            size="md"
          >
            <p>{meta.description}</p>
            <Field label="Reason (optional)" htmlFor={`status-reason-${action}`} hint="Captured in Blueprint audit metadata; at most 500 characters.">
              <input
                id={`status-reason-${action}`}
                className="input"
                type="text"
                value={reason}
                maxLength={500}
                onChange={(e) => setReason(e.target.value)}
                placeholder="e.g. support request #123"
              />
            </Field>
            <p className="muted-text small">
              The server account API receives the action and your typed confirmation echo <span className="mono">{detail.account_id}</span>.
            </p>
          </ConfirmDialog>
        );
      })}

      <ConfirmDialog
        open={revokeOpen}
        title="Revoke active sessions"
        eyebrow="Server account API"
        tone="danger"
        confirmWord="REVOKE SESSIONS"
        confirmLabel="Revoke sessions"
        busy={busy}
        error={actionError}
        disabled={!canMutate}
        disabledNote="Account mutations fail closed without a configured server account API URL and scoped service token."
        onCancel={() => {
          if (!busy) {
            setRevokeOpen(false);
            setActionError(null);
          }
        }}
        onConfirm={() => void runRevoke()}
      >
        <p>Revokes every active online session for <span className="mono">{detail.account}</span> through the loopback server account API. The player must sign in again.</p>
      </ConfirmDialog>

      <ConfirmDialog
        open={resetOpen}
        title="Reset credential"
        eyebrow="Server account API"
        tone="danger"
        confirmWord="RESET CREDENTIAL"
        confirmLabel="Reset credential"
        busy={busy}
        error={actionError}
        disabled={!canMutate}
        disabledNote="Account mutations fail closed without a configured server account API URL and scoped service token."
        onCancel={() => {
          if (!busy) {
            setResetOpen(false);
            setActionError(null);
          }
        }}
        onConfirm={() => void runReset()}
        size="md"
      >
        <p>Revokes active sessions and issues a single-use enrollment ticket for <span className="mono">{detail.account}</span>. The ticket is returned once and is never logged or audited.</p>
        <Field label="Ticket expiry (seconds)" htmlFor="reset-expires" hint="1–604800 seconds; defaults to 600.">
          <input
            id="reset-expires"
            className="input mono"
            type="number"
            min={1}
            max={604800}
            value={resetExpires}
            onChange={(e) => setResetExpires(e.target.value)}
          />
        </Field>
        <label className="field-label" htmlFor="reset-must-change">
          <input
            id="reset-must-change"
            type="checkbox"
            checked={resetMustChange}
            onChange={(e) => setResetMustChange(e.target.checked)}
          />{' '}
          Require credential change at next sign-in
        </label>
      </ConfirmDialog>

      <Modal
        open={secretResult !== null}
        onClose={() => setSecretResult(null)}
        title={secretResult?.title || 'One-time credential'}
        eyebrow="Shown once"
        size="md"
        footer={
          <button type="button" className="btn btn-primary" onClick={() => setSecretResult(null)}>
            I have copied it
          </button>
        }
      >
        {secretResult ? (
          <div className="stack">
            <InlineAlert tone="warn" compact icon="key" title="One-time secret">
              {secretResult.note}
            </InlineAlert>
            <div className="pill-row">
              <span className="mono">{secretResult.value || '—'}</span>
              {secretResult.value ? <CopyButton value={secretResult.value} label={secretResult.label} /> : null}
            </div>
          </div>
        ) : null}
      </Modal>
    </div>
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
      disabledNote="Account mutations fail closed without a configured server account API URL and scoped service token."
      onCancel={() => {
        if (!busy) onClose();
      }}
      onConfirm={() => void submit('CREATE INVITE CODE')}
      size="md"
    >
      <p>Creates a one-time invite code through the loopback server account API. The raw <span className="mono">tinv_…</span> code is returned once.</p>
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
