import { useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { api, toApiError } from '../api';
import { useAsync } from '../hooks';
import { normalizeAdmins } from '../normalize';
import type { AdminSummary, DatabaseHealth, Feature, Role } from '../types';
import { isAdminRole, ROLE_OPTIONS, roleLabel, useDatabaseMode, useSession } from '../session';
import { cx, fmtRelative } from '../format';
import { Icon } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { useToast } from '../components/Toast';
import {
  AccessNotice,
  Card,
  CopyButton,
  EmptyState,
  EnvironmentBadge,
  ErrorState,
  FeaturePill,
  Field,
  InlineAlert,
  PageHeader,
  Pill,
  RolePill,
  Segmented,
  SkeletonRows,
} from '../components/ui';

/* ------------------------------------------------------------------ */
/* Register timestamps: visible date, clock and browser timezone       */
/* ------------------------------------------------------------------ */

const STAMP_FMT = new Intl.DateTimeFormat('en-GB', {
  day: '2-digit',
  month: 'short',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hourCycle: 'h23',
  timeZoneName: 'shortOffset',
});

interface StampParts {
  date: string;
  time: string;
  zone: string;
  full: string;
  iso: string;
}

function stampParts(ms: number): StampParts | null {
  if (!Number.isFinite(ms)) return null;
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return null;
  try {
    const parts = STAMP_FMT.formatToParts(d);
    const pick = (type: string) => parts.find((p) => p.type === type)?.value ?? '';
    const date = `${pick('day')} ${pick('month')} ${pick('year')}`;
    const time = `${pick('hour')}:${pick('minute')}:${pick('second')}`;
    const zone = pick('timeZoneName');
    return { date, time, zone, full: `${date} · ${time} ${zone}`, iso: d.toISOString() };
  } catch {
    return null;
  }
}

function Stamp({ ms, empty }: { ms: number | null; empty: string }) {
  const parts = ms !== null ? stampParts(ms) : null;
  if (!parts) return <span className="admins-stamp-empty">{empty}</span>;
  const rel = fmtRelative(ms);
  const title = [parts.iso, parts.full, rel && rel !== '—' ? rel : ''].filter(Boolean).join(' · ');
  return (
    <span className="admins-stamp" title={title}>
      <span className="admins-stamp-date mono">{parts.date}</span>
      <span className="admins-stamp-time mono">
        {parts.time} {parts.zone}
      </span>
    </span>
  );
}

type AdminDialog = { mode: 'create' } | { mode: 'edit'; admin: AdminSummary } | { mode: 'delete'; admin: AdminSummary } | null;

function roleHint(role: string): string {
  return ROLE_OPTIONS.find((r) => r.value === role)?.hint ?? '';
}

export function SettingsPage() {
  const { user, features, capabilitiesLoaded, environment } = useSession();
  const dbMode = useDatabaseMode();
  const admin = isAdminRole(user.role);
  const implemented = features.filter((f) => f.status === 'implemented').length;
  const partial = features.filter((f) => f.status === 'partial').length;
  const attention = features.filter((f) => f.status === 'unavailable' || f.status === 'evidence_blocked').length;

  return (
    <div className="settings-page">
      <PageHeader
        title="Settings & Admins"
        description="Manage who can operate Blueprint, change your own password, and review the environment and capabilities this build reports."
      />

      <div className="stack-lg settings-stack">
        <section className="settings-strip" aria-label="Environment and access summary">
          <div className="settings-strip-cell">
            <div className="settings-strip-label">
              <span className="settings-strip-mark" aria-hidden="true" />
              Environment
            </div>
            <EnvironmentBadge environment={environment} />
            <p className="settings-strip-text">
              {environment.description || (environment.is_live ? 'Live player data. Every change is immediate and audited.' : 'No environment description was reported.')}
            </p>
            <p className="settings-strip-note">
              Set on the host via <code className="mono">TINSLEY_BLUEPRINT_ENVIRONMENT</code>; it cannot be changed from the interface.
            </p>
          </div>
          <div className="settings-strip-cell">
            <div className="settings-strip-label">
              <span className="settings-strip-mark" aria-hidden="true" />
              Your access
            </div>
            <div className="settings-strip-identity">
              <span className="account-name">
                <span className="mono">{user.username}</span>
                <RolePill role={user.role} />
              </span>
              <Pill tone={user.developer_mode ? 'gold' : 'muted'} icon={user.developer_mode ? 'key' : 'lock'} dot>
                {user.developer_mode ? 'Developer Mode on' : 'Standard session'}
              </Pill>
            </div>
            <p className="settings-strip-text">{roleHint(user.role) || 'Your role determines the pages and actions available in the shell.'}</p>
          </div>
          <div className="settings-strip-cell">
            <div className="settings-strip-label">
              <span className="settings-strip-mark" aria-hidden="true" />
              Platform capabilities
            </div>
            {!capabilitiesLoaded ? (
              <span className="settings-strip-loading">
                <span className="spinner spinner-inline" aria-hidden="true" /> Loading capabilities…
              </span>
            ) : features.length === 0 ? (
              <span className="muted-text small">No capability list reported.</span>
            ) : (
              <>
                <div className="pill-row settings-strip-pills">
                  <Pill tone="ok" dot>
                    {implemented} implemented
                  </Pill>
                  {partial > 0 ? (
                    <Pill tone="warn" dot>
                      {partial} partial
                    </Pill>
                  ) : null}
                  {attention > 0 ? (
                    <Pill tone="muted" dot>
                      {attention} unavailable or blocked
                    </Pill>
                  ) : null}
                </div>
                <p className="settings-strip-text">Controls are gated by these server-reported capabilities, so the interface never offers an action the backend cannot honour.</p>
              </>
            )}
          </div>
        </section>

        {dbMode ? <DatabaseHealthSection /> : null}

        {admin ? (
          <AdminsSection />
        ) : (
          <AccessNotice required="owner or admin">
            Managing administrators requires an owner or admin role. You can still change your own password and review platform capabilities below.
          </AccessNotice>
        )}

        <div className="grid grid-settings">
          <PasswordSection />
          <CapabilitiesSection />
        </div>
      </div>
    </div>
  );
}

/* ================================================================== */
/* Database health (G4 database mode)                                  */
/* ================================================================== */

function DatabaseHealthSection() {
  const state = useAsync<DatabaseHealth>(
    (signal) => api<DatabaseHealth>('/api/database/health', { signal }),
    [],
  );
  const health = state.data;

  return (
    <Card
      title="Database health"
      className="settings-db-card"
      actions={
        <>
          {health ? (
            <Pill tone={health.ok ? 'ok' : 'warn'} dot>
              {health.status}
            </Pill>
          ) : null}
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => state.reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={14} />
            {state.loading && health ? 'Refreshing…' : 'Refresh'}
          </button>
        </>
      }
    >
      {state.error && !health ? (
        <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load database health" />
      ) : state.loading && !health ? (
        <SkeletonRows rows={5} />
      ) : health ? (
        <div className="stack">
          <div className="pill-row">
            <Pill tone={health.schema_ok ? 'ok' : 'danger'} mono>
              schema {health.schema_version} / expected {health.expected_schema_version}
            </Pill>
            <Pill tone={health.role === 'tinsley_blueprint' ? 'ok' : 'warn'} mono>
              role {health.role || 'unknown'}
            </Pill>
            <Pill tone="muted" mono>
              latency {health.latency_ms} ms
            </Pill>
            <Pill tone="muted" mono>
              pool {health.pool.size} open · {health.pool.idle} idle
            </Pill>
            <Pill tone={health.account_api_configured ? 'ok' : 'warn'} dot>
              {health.account_api_configured ? 'Account API configured' : 'Account API unavailable'}
            </Pill>
            <Pill tone={health.game_write_privilege ? 'danger' : 'ok'} dot>
              {health.game_write_privilege ? 'Unexpected game write privilege' : 'No game-table write privilege'}
            </Pill>
          </div>
          <p className="muted-text small">
            Connected to <span className="mono">{health.database || 'database'}</span> on PostgreSQL{' '}
            <span className="mono">{health.server_version || 'unknown'}</span> · {health.accounts_visible ?? '—'} visible account(s) in{' '}
            <span className="mono">game.v_account_summary</span>. {health.note}
          </p>

          <div className="table-wrap">
            <table className="table table-compact">
              <thead>
                <tr>
                  <th scope="col">Posture check</th>
                  <th scope="col">Result</th>
                  <th scope="col">Detail</th>
                </tr>
              </thead>
              <tbody>
                {health.checks.map((c) => (
                  <tr key={c.id}>
                    <td>{c.label}</td>
                    <td>
                      <Pill tone={c.ok ? 'ok' : 'danger'} dot>
                        {c.ok ? 'Pass' : 'Fail'}
                      </Pill>
                    </td>
                    <td>{c.note}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <h3 className="subhead-title">Blueprint read relations</h3>
          <div className="table-wrap">
            <table className="table table-compact">
              <thead>
                <tr>
                  <th scope="col">Relation</th>
                  <th scope="col">Purpose</th>
                  <th scope="col">SELECT</th>
                </tr>
              </thead>
              <tbody>
                {health.readable.map((r) => (
                  <tr key={r.id || r.relation}>
                    <td className="mono">{r.relation}</td>
                    <td>{r.purpose}</td>
                    <td>
                      <Pill tone={r.select ? 'ok' : 'danger'} dot>
                        {r.select ? 'granted' : 'missing'}
                      </Pill>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <h3 className="subhead-title">Required read view grants</h3>
          <p className="muted-text small">
            Required gameplay/snapshot/access read views granted to <span className="mono">tinsley_blueprint</span> by forward-only migration{' '}
            <span className="mono">0006_blueprint_read_models.sql</span>. Blueprint never requests elevated privileges at runtime and holds no write
            privilege on <span className="mono">game</span>/<span className="mono">access</span> tables.
            {health.missing_grants && health.missing_grants.length > 0 ? (
              <>
                {' '}
                Missing: <span className="mono">{health.missing_grants.join(', ')}</span>.
              </>
            ) : null}
          </p>
          <div className="table-wrap">
            <table className="table table-compact">
              <thead>
                <tr>
                  <th scope="col">Relation</th>
                  <th scope="col">Feature</th>
                  <th scope="col">Why it is needed</th>
                  <th scope="col">Granted</th>
                </tr>
              </thead>
              <tbody>
                {health.recommended_grants.map((r) => (
                  <tr key={r.relation}>
                    <td className="mono">{r.relation}</td>
                    <td>{r.feature || '—'}</td>
                    <td>{r.purpose}</td>
                    <td>
                      <Pill tone={r.granted ? 'ok' : 'muted'} dot>
                        {r.granted ? 'granted' : 'not granted'}
                      </Pill>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      ) : null}
    </Card>
  );
}

/* ================================================================== */
/* Administrators                                                      */
/* ================================================================== */

function AdminsSection() {
  const { user } = useSession();
  const toast = useToast();
  const state = useAsync<AdminSummary[]>((signal) => api<unknown>('/api/admins', { signal }).then(normalizeAdmins), []);
  const [dialog, setDialog] = useState<AdminDialog>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const admins = state.data ?? [];
  const ownerCount = admins.filter((a) => a.role === 'owner').length;

  const confirmDelete = async () => {
    if (!dialog || dialog.mode !== 'delete' || deleting) return;
    setDeleting(true);
    setDeleteError(null);
    try {
      await api<unknown>(`/api/admins/${encodeURIComponent(dialog.admin.username)}`, { method: 'DELETE' });
      toast.push(`Administrator “${dialog.admin.username}” was removed. Their sessions can no longer act.`, 'ok', 'Administrator deleted');
      setDeleting(false);
      setDialog(null);
      state.reload(true);
    } catch (err) {
      setDeleteError(toApiError(err).message);
      setDeleting(false);
    }
  };

  return (
    <>
      <Card
        title="Administrators"
        className="admins-card"
        flush
        actions={
          <>
            {state.data ? (
              <span className="admins-count mono">
                {admins.length} account{admins.length === 1 ? '' : 's'} · {ownerCount} owner{ownerCount === 1 ? '' : 's'}
              </span>
            ) : null}
            <button type="button" className="btn btn-sm btn-ghost" onClick={() => state.reload(true)} disabled={state.loading}>
              <Icon name="refresh" size={14} />
              Refresh
            </button>
            <button type="button" className="btn btn-sm btn-primary" onClick={() => setDialog({ mode: 'create' })}>
              <Icon name="userPlus" size={15} />
              Add administrator
            </button>
          </>
        }
      >
        {state.loading && !state.data ? (
          <div className="pad">
            <SkeletonRows rows={4} />
          </div>
        ) : state.error && !state.data ? (
          <div className="pad">
            <ErrorState error={state.error} onRetry={() => state.reload(false)} title="Could not load administrators" />
          </div>
        ) : admins.length === 0 ? (
          <div className="pad">
            <EmptyState compact icon="users" title="No administrators listed" hint="The backend returned an empty administrator list." />
          </div>
        ) : (
          <>
            {state.error ? (
              <div className="pad-x admins-inline-error">
                <InlineAlert tone="warn" compact>
                  Refresh failed — showing the last successful list: {state.error.message}
                </InlineAlert>
              </div>
            ) : null}
            <div className="table-wrap admins-table-wrap">
              <table className="table table-hover admins-table">
                <thead>
                  <tr>
                    <th scope="col">Administrator</th>
                    <th scope="col">Role &amp; permissions</th>
                    <th scope="col">Created</th>
                    <th scope="col">Last login</th>
                    <th scope="col" className="col-actions">
                      <span className="sr-only">Actions</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {admins.map((a) => {
                    const isSelf = a.username === user.username;
                    const lastOwner = a.role === 'owner' && ownerCount <= 1;
                    const deleteBlocked = isSelf ? 'You cannot delete your own account.' : lastOwner ? 'The last owner cannot be deleted.' : null;
                    return (
                      <tr key={a.username}>
                        <td>
                          <span className="admin-identity">
                            <span className="admin-monogram" aria-hidden="true">
                              {a.username.slice(0, 2).toUpperCase()}
                            </span>
                            <span className="admin-identity-text">
                              <span className="admin-username mono">{a.username}</span>
                              {isSelf ? <Pill tone="info">You</Pill> : null}
                            </span>
                          </span>
                        </td>
                        <td>
                          <RolePill role={a.role} />
                          <div className="cell-sub admin-role-hint">{roleHint(a.role)}</div>
                        </td>
                        <td className="admins-stamp-cell">
                          <Stamp ms={a.created_at_ms} empty="—" />
                        </td>
                        <td className="admins-stamp-cell">
                          <Stamp ms={a.last_login_ms} empty="Never" />
                        </td>
                        <td className="col-actions">
                          <div className="row-actions">
                            <button
                              type="button"
                              className="btn btn-sm btn-ghost"
                              onClick={() => setDialog({ mode: 'edit', admin: a })}
                              aria-label={`Edit ${a.username}`}
                              title={`Edit ${a.username}`}
                            >
                              <Icon name="edit" size={14} />
                              Edit
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm btn-ghost btn-danger-text"
                              onClick={() => {
                                setDeleteError(null);
                                setDialog({ mode: 'delete', admin: a });
                              }}
                              disabled={Boolean(deleteBlocked)}
                              aria-label={`Delete ${a.username}`}
                              title={deleteBlocked ?? `Delete ${a.username}`}
                            >
                              <Icon name="trash" size={14} />
                              Delete
                            </button>
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <div className="table-note">
              <Icon name="info" size={14} />
              You cannot delete your own account or the last remaining owner. Passwords and hashes are never returned by the API.
            </div>
          </>
        )}
      </Card>

      {dialog?.mode === 'create' ? (
        <AdminFormDialog
          mode="create"
          admin={null}
          onClose={() => setDialog(null)}
          onSaved={() => {
            setDialog(null);
            state.reload(true);
          }}
        />
      ) : null}

      {dialog?.mode === 'edit' ? (
        <AdminFormDialog
          mode="edit"
          admin={dialog.admin}
          ownerCount={ownerCount}
          onClose={() => setDialog(null)}
          onSaved={() => {
            setDialog(null);
            state.reload(true);
          }}
        />
      ) : null}

      <ConfirmDialog
        open={dialog?.mode === 'delete'}
        eyebrow="Administrators"
        title={dialog?.mode === 'delete' ? `Delete administrator “${dialog.admin.username}”?` : 'Delete administrator?'}
        tone="danger"
        confirmWord={dialog?.mode === 'delete' ? dialog.admin.username : ''}
        confirmLabel="Delete administrator"
        busy={deleting}
        error={deleteError}
        onCancel={() => {
          if (!deleting) setDialog(null);
        }}
        onConfirm={() => void confirmDelete()}
        size="md"
      >
        {dialog?.mode === 'delete' ? (
          <div className="stack-sm">
            <InlineAlert tone="danger" compact icon="alertTriangle" title="Access is removed immediately">
              <strong className="mono">{dialog.admin.username}</strong> ({roleLabel(dialog.admin.role)}) loses access to Blueprint right away and their sessions can no
              longer act. This cannot be undone from the interface.
            </InlineAlert>
            <p className="confirm-text">
              Type the username <code className="mono">{dialog.admin.username}</code> below to confirm. Owner and admin accounts are powerful — make sure another
              owner still exists.
            </p>
          </div>
        ) : null}
      </ConfirmDialog>
    </>
  );
}

const GEN_ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_=+';

function generatePassword(length = 20): string {
  const out: string[] = [];
  const cryptoObj = typeof window !== 'undefined' ? window.crypto : undefined;
  if (cryptoObj && typeof cryptoObj.getRandomValues === 'function') {
    const buf = new Uint32Array(length);
    cryptoObj.getRandomValues(buf);
    for (let i = 0; i < length; i += 1) out.push(GEN_ALPHABET[buf[i] % GEN_ALPHABET.length]);
    return out.join('');
  }
  for (let i = 0; i < length; i += 1) out.push(GEN_ALPHABET[Math.floor(Math.random() * GEN_ALPHABET.length)]);
  return out.join('');
}

function AdminFormDialog({
  mode,
  admin,
  ownerCount,
  onClose,
  onSaved,
}: {
  mode: 'create' | 'edit';
  admin: AdminSummary | null;
  ownerCount?: number;
  onClose: () => void;
  onSaved: () => void;
}) {
  const toast = useToast();
  const [username, setUsername] = useState(admin?.username ?? '');
  const [role, setRole] = useState<Role>(admin?.role ?? 'readonly');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(mode === 'create');
  const [generated, setGenerated] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pwRef = useRef<HTMLInputElement>(null);

  const usernameValue = username.trim();
  const trimmedPassword = password.trim();

  const issues: string[] = [];
  if (mode === 'create') {
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(usernameValue)) issues.push('Username must be 1–64 characters: letters, digits, underscores or hyphens (dots are not allowed).');
    if (trimmedPassword.length < 8) issues.push('Password must be at least 8 characters.');
  } else if (password !== '' && trimmedPassword.length < 8) {
    issues.push('The new password must be at least 8 characters (or leave it blank to keep the current one).');
  }

  const submit = async () => {
    if (busy) return;
    if (issues.length > 0) {
      setError(issues[0]);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (mode === 'create') {
        await api<unknown>('/api/admins', { method: 'POST', body: { username: usernameValue, password: trimmedPassword, role } });
        toast.push(`Administrator “${usernameValue}” created with the ${roleLabel(role)} role. They can sign in immediately.`, 'ok', 'Administrator added');
      } else if (admin) {
        const body: { role: Role; password?: string } = { role };
        if (trimmedPassword.length > 0) body.password = trimmedPassword;
        await api<unknown>(`/api/admins/${encodeURIComponent(admin.username)}`, { method: 'PATCH', body });
        toast.push(`Administrator “${admin.username}” updated${trimmedPassword.length > 0 ? ' — the password was changed' : ''}.`, 'ok', 'Administrator updated');
      }
      onSaved();
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  const onGenerate = () => {
    const pw = generatePassword(20);
    setPassword(pw);
    setShowPassword(true);
    setGenerated(true);
    setError(null);
    window.setTimeout(() => pwRef.current?.focus(), 20);
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      eyebrow="Administrators"
      title={mode === 'create' ? 'Add administrator' : `Edit “${admin?.username ?? ''}”`}
      size="md"
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => void submit()}
            disabled={busy || issues.length > 0}
            title={issues[0] ?? (mode === 'create' ? 'Create administrator' : 'Save changes')}
          >
            {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={15} />}
            {busy ? 'Saving…' : mode === 'create' ? 'Create administrator' : 'Save changes'}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <Field
          label="Username"
          htmlFor="admin-username"
          required
          hint={mode === 'edit' ? 'Usernames cannot be changed. Create a new account and delete this one instead.' : 'Used to sign in. 1–64 letters, digits, underscores or hyphens — dots are not allowed.'}
          error={
            mode === 'create' && username && !/^[A-Za-z0-9_-]{1,64}$/.test(usernameValue)
              ? 'Use 1–64 letters, digits, underscores or hyphens (no dots).'
              : undefined
          }
        >
          <input
            id="admin-username"
            className="input mono"
            data-autofocus={mode === 'create' ? true : undefined}
            type="text"
            value={username}
            onChange={(e) => setUsername(e.target.value)}
            disabled={mode === 'edit' || busy}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            maxLength={64}
            placeholder="e.g. curator"
          />
        </Field>

        <Field label="Role" htmlFor="admin-role" required hint={ROLE_OPTIONS.find((r) => r.value === role)?.hint}>
          <select id="admin-role" className="select" value={role} onChange={(e) => setRole(e.target.value as Role)} disabled={busy}>
            {ROLE_OPTIONS.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </Field>

        <div className="role-register">
          <div className="role-register-head">
            <span className="role-register-title">Role-permission matrix</span>
            <span className="role-register-hint">Built-in roles and the scope each one grants. Selecting a row sets the role.</span>
          </div>
          <div className="role-matrix" role="group" aria-label="Role permissions">
            {ROLE_OPTIONS.map((r) => (
              <button
                key={r.value}
                type="button"
                className={cx('role-option', role === r.value && 'is-active')}
                aria-pressed={role === r.value}
                onClick={() => {
                  if (!busy) setRole(r.value);
                }}
                disabled={busy}
              >
                <span className="role-option-head">
                  <RolePill role={r.value} />
                  {role === r.value ? (
                    <span className="role-option-check" aria-hidden="true">
                      <Icon name="check" size={13} />
                    </span>
                  ) : null}
                </span>
                <span className="role-option-hint">{r.hint}</span>
              </button>
            ))}
          </div>
        </div>

        {mode === 'edit' && admin?.role === 'owner' && (ownerCount ?? 0) <= 1 && role !== 'owner' ? (
          <InlineAlert tone="warn" compact icon="alertTriangle" title="Last owner">
            {admin.username} is the only owner. The server rejects demoting the last owner with HTTP 409 — promote another owner first.
          </InlineAlert>
        ) : null}

        <Field
          label={mode === 'create' ? 'Password' : 'New password (optional)'}
          htmlFor="admin-password"
          required={mode === 'create'}
          hint={
            mode === 'create'
              ? 'At least 8 characters. Share it with the administrator through a private channel; it is never shown again by the API.'
              : 'Leave blank to keep the current password. At least 8 characters if set.'
          }
        >
          <div className="input-affix">
            <input
              ref={pwRef}
              id="admin-password"
              className="input mono"
              type={showPassword ? 'text' : 'password'}
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                setGenerated(false);
              }}
              autoComplete="new-password"
              spellCheck={false}
              maxLength={200}
              placeholder={mode === 'edit' ? 'Leave blank to keep current password' : 'At least 8 characters'}
              disabled={busy}
            />
            <button
              type="button"
              className="icon-btn input-affix-btn"
              onClick={() => setShowPassword((s) => !s)}
              aria-label={showPassword ? 'Hide password' : 'Show password'}
              title={showPassword ? 'Hide password' : 'Show password'}
            >
              <Icon name={showPassword ? 'eyeOff' : 'eye'} size={16} />
            </button>
          </div>
        </Field>

        <div className="pw-tools">
          <button type="button" className="btn btn-sm" onClick={onGenerate} disabled={busy}>
            <Icon name="key" size={14} />
            Generate strong password
          </button>
          {password ? <CopyButton value={password} label="password" /> : null}
          {generated ? (
            <span className="pw-generated">
              <Icon name="alertTriangle" size={13} /> Copy this password now — it cannot be retrieved after you save.
            </span>
          ) : null}
        </div>

        {error ? (
          <InlineAlert tone="danger" compact title="The server rejected the change">
            {error}
          </InlineAlert>
        ) : null}
      </div>
    </Modal>
  );
}

/* ================================================================== */
/* Own password                                                        */
/* ================================================================== */

function PasswordSection() {
  const { user, openDevMode } = useSession();
  const toast = useToast();
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [confirmValue, setConfirmValue] = useState('');
  const [show, setShow] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [fieldIssue, setFieldIssue] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setError(null);
    setFieldIssue(null);
    if (!current) {
      setFieldIssue('Enter your current password.');
      return;
    }
    if (next.length < 8) {
      setFieldIssue('The new password must be at least 8 characters.');
      return;
    }
    if (next !== confirmValue) {
      setFieldIssue('The new password and its confirmation do not match.');
      return;
    }
    if (next === current) {
      setFieldIssue('Choose a new password that differs from the current one.');
      return;
    }
    setBusy(true);
    try {
      await api<unknown>('/api/auth/password', { method: 'POST', body: { current_password: current, new_password: next } });
      setBusy(false);
      setCurrent('');
      setNext('');
      setConfirmValue('');
      toast.push('Your password was changed. Use it the next time you sign in.', 'ok', 'Password updated');
    } catch (err) {
      setError(toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <Card title="Profile & password" className="settings-cred-card">
      <div className="stack-sm">
        <div className="account-summary">
          <span className="account-monogram" aria-hidden="true">
            {user.username.slice(0, 2).toUpperCase()}
          </span>
          <div className="grow">
            <div className="account-name">
              <span className="mono">{user.username}</span> <RolePill role={user.role} />
            </div>
            <div className="muted-text small">
              Signed in with {roleLabel(user.role)} access · Developer Mode {user.developer_mode ? 'enabled' : 'off'}
            </div>
          </div>
          <div className="account-actions">
            <Pill tone={user.developer_mode ? 'gold' : 'muted'} icon={user.developer_mode ? 'key' : 'lock'} dot>
              {user.developer_mode ? 'Elevated' : 'Standard'}
            </Pill>
            {isAdminRole(user.role) ? (
              <button type="button" className="btn btn-sm" onClick={() => openDevMode(!user.developer_mode)}>
                {user.developer_mode ? 'Lock Developer Mode' : 'Enable Developer Mode'}
              </button>
            ) : null}
          </div>
        </div>

        <form className="form-stack settings-pw-form" onSubmit={submit}>
          <h3 className="form-title settings-form-title">Change your password</h3>
          <Field label="Current password" htmlFor="pw-current" required>
            <input
              id="pw-current"
              className="input"
              type={show ? 'text' : 'password'}
              value={current}
              onChange={(e) => setCurrent(e.target.value)}
              autoComplete="current-password"
              disabled={busy}
              placeholder="Your current password"
            />
          </Field>
          <div className="grid grid-2 settings-pw-grid">
            <Field label="New password" htmlFor="pw-new" required hint="At least 8 characters.">
              <input
                id="pw-new"
                className="input"
                type={show ? 'text' : 'password'}
                value={next}
                onChange={(e) => setNext(e.target.value)}
                autoComplete="new-password"
                disabled={busy}
                placeholder="New password"
              />
            </Field>
            <Field label="Confirm new password" htmlFor="pw-confirm" required>
              <input
                id="pw-confirm"
                className="input"
                type={show ? 'text' : 'password'}
                value={confirmValue}
                onChange={(e) => setConfirmValue(e.target.value)}
                autoComplete="new-password"
                disabled={busy}
                placeholder="Repeat new password"
              />
            </Field>
          </div>

          <label className="check check-line">
            <input type="checkbox" checked={show} onChange={(e) => setShow(e.target.checked)} />
            <span>Show passwords while typing</span>
          </label>

          {fieldIssue ? (
            <InlineAlert tone="warn" compact>
              {fieldIssue}
            </InlineAlert>
          ) : null}
          {error ? (
            <InlineAlert tone="danger" compact title="Password change failed">
              {error}
            </InlineAlert>
          ) : null}

          <div className="form-actions">
            <button type="submit" className="btn btn-primary" disabled={busy}>
              {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="key" size={15} />}
              {busy ? 'Updating…' : 'Update password'}
            </button>
            <span className="fine-print">Changing your password does not sign out other sessions automatically; sign out if you suspect misuse.</span>
          </div>
        </form>
      </div>
    </Card>
  );
}

/* ================================================================== */
/* Capabilities                                                        */
/* ================================================================== */

/**
 * Implementation details for a capability. User-facing notes stay in the main
 * cell; endpoints, storage, migrations and failure blockers live behind this
 * disclosure so technical detail is available without cluttering the register.
 */
function CapabilityTechDetails({ feature }: { feature: Feature }) {
  const tech = feature.technical;
  const diag = feature.diagnostics;
  const endpoints = tech?.endpoints ?? [];
  const storage = tech?.storage ?? [];
  const migrations = tech?.migrations ?? [];
  const blockers = diag?.blockers ?? [];
  const hasDetails = Boolean(
    tech?.mode ||
      endpoints.length ||
      storage.length ||
      migrations.length ||
      tech?.implementation ||
      blockers.length ||
      diag?.failure_mode,
  );
  if (!hasDetails) return null;
  return (
    <details className="disclosure cap-row-tech">
      <summary>Technical details</summary>
      <dl className="kv kv-compact">
        {tech?.mode ? (
          <div className="kv-row">
            <dt>Mode</dt>
            <dd className="mono">{tech.mode}</dd>
          </div>
        ) : null}
        {endpoints.length > 0 ? (
          <div className="kv-row">
            <dt>Endpoints</dt>
            <dd className="mono">{endpoints.join(', ')}</dd>
          </div>
        ) : null}
        {storage.length > 0 ? (
          <div className="kv-row">
            <dt>Storage</dt>
            <dd className="mono">{storage.join(', ')}</dd>
          </div>
        ) : null}
        {migrations.length > 0 ? (
          <div className="kv-row">
            <dt>Migrations</dt>
            <dd className="mono">{migrations.join(', ')}</dd>
          </div>
        ) : null}
        {tech?.implementation ? (
          <div className="kv-row">
            <dt>Implementation</dt>
            <dd>{tech.implementation}</dd>
          </div>
        ) : null}
        {diag?.failure_mode ? (
          <div className="kv-row">
            <dt>Failure mode</dt>
            <dd>{diag.failure_mode}</dd>
          </div>
        ) : null}
        {blockers.length > 0 ? (
          <div className="kv-row">
            <dt>Blockers</dt>
            <dd>
              <ul className="cap-blockers">
                {blockers.map((b, i) => (
                  <li key={i}>{b}</li>
                ))}
              </ul>
            </dd>
          </div>
        ) : null}
      </dl>
    </details>
  );
}

type CapFilter = 'all' | 'implemented' | 'partial' | 'attention';

function CapabilitiesSection() {
  const { features, capabilitiesLoaded, reloadCapabilities, capabilityMeta } = useSession();
  const [filter, setFilter] = useState<CapFilter>('all');
  const summary = {
    implemented: features.filter((f) => f.status === 'implemented').length,
    partial: features.filter((f) => f.status === 'partial').length,
    unavailable: features.filter((f) => f.status === 'unavailable').length,
    evidence_blocked: features.filter((f) => f.status === 'evidence_blocked').length,
  };
  const shown = features.filter((f) => {
    if (filter === 'all') return true;
    if (filter === 'implemented') return f.status === 'implemented';
    if (filter === 'partial') return f.status === 'partial';
    return f.status === 'unavailable' || f.status === 'evidence_blocked';
  });

  return (
    <Card
      title="Capabilities"
      className="settings-cap-card"
      actions={
        <button type="button" className="btn btn-sm btn-ghost" onClick={reloadCapabilities}>
          <Icon name="refresh" size={14} />
          Reload
        </button>
      }
    >
      <div className="stack-sm">
        <p className="muted-text small cap-intro">
          Reported by <code className="mono">GET /api/capabilities</code>. The interface reads this list so it never offers controls the server cannot honour.
        </p>
        {capabilityMeta?.phase || capabilityMeta?.mode ? (
          <div className="pill-row cap-meta-row">
            {capabilityMeta.phase ? (
              <Pill tone="gold" dot>
                {capabilityMeta.phase}
                {capabilityMeta.stage ? ` · ${capabilityMeta.stage}` : ''}
              </Pill>
            ) : null}
            {capabilityMeta.mode ? (
              <Pill tone="muted" mono>
                mode {capabilityMeta.mode}
              </Pill>
            ) : null}
            {typeof capabilityMeta.account_api_configured === 'boolean' ? (
              <Pill tone={capabilityMeta.account_api_configured ? 'ok' : 'warn'} dot>
                {capabilityMeta.account_api_configured ? 'Account API configured' : 'Account API unavailable'}
              </Pill>
            ) : null}
            {typeof capabilityMeta.capability_schema === 'number' ? (
              <Pill tone="muted" mono>
                schema {capabilityMeta.capability_schema}
              </Pill>
            ) : null}
          </div>
        ) : null}

        {!capabilitiesLoaded ? (
          <p className="muted-text">
            <span className="spinner spinner-inline" aria-hidden="true" /> Loading capabilities…
          </p>
        ) : features.length === 0 ? (
          <InlineAlert tone="warn" compact icon="alertTriangle" title="No capability list available">
            The backend did not return a capability list. Role checks still apply, and unavailable actions fail closed on the server.
          </InlineAlert>
        ) : (
          <>
            <div className="cap-summary-row">
              <Pill tone="ok" dot>
                {summary.implemented} implemented
              </Pill>
              <Pill tone="warn" dot>
                {summary.partial} partial
              </Pill>
              <Pill tone="muted" dot>
                {summary.unavailable} unavailable
              </Pill>
              <Pill tone="violet" dot>
                {summary.evidence_blocked} blocked
              </Pill>
            </div>

            <div className="cap-filter">
              <Segmented<CapFilter>
                ariaLabel="Filter capabilities by status"
                value={filter}
                onChange={setFilter}
                options={[
                  { value: 'all', label: `All ${features.length}` },
                  { value: 'implemented', label: 'Implemented' },
                  { value: 'partial', label: 'Partial' },
                  { value: 'attention', label: 'Unavailable / blocked' },
                ]}
              />
              <span className="cap-filter-count mono">
                {shown.length} of {features.length} shown
              </span>
            </div>

            {shown.length === 0 ? (
              <EmptyState compact icon="check" title="Nothing in this group" hint="Every reported capability has a different status." />
            ) : (
              <div className="table-wrap cap-register-wrap">
                <table className="table cap-register">
                  <thead>
                    <tr>
                      <th scope="col">Capability</th>
                      <th scope="col" className="cap-col-status">
                        Status
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {shown.map((f) => (
                      <tr key={f.id}>
                        <td className="cap-cell">
                          <span className="cap-row-label">{f.label || f.id}</span>
                          <span className="mono cap-row-id">{f.id}</span>
                          {f.note ? <span className="cap-row-note">{f.note}</span> : null}
                          <CapabilityTechDetails feature={f} />
                        </td>
                        <td className="cap-col-status">
                          <FeaturePill status={f.status} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </>
        )}
      </div>
    </Card>
  );
}
