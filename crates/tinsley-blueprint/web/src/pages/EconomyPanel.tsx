import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { ApiError, api, toApiError } from '../api';
import { useAsync } from '../hooks';
import { normalizeProfile, normalizeProfiles } from '../normalize';
import type { EconomyProfile, EconomyProfilesResponse } from '../types';
import { isAdminRole, useCapability, useSession } from '../session';
import { cx, fmtDateTime, fmtNumber, fmtRelative } from '../format';
import { Icon } from '../components/Icons';
import { ConfirmDialog } from '../components/ConfirmDialog';
import { Modal } from '../components/Modal';
import { DataValue } from '../components/DataValue';
import { useToast } from '../components/Toast';
import { CapabilityNotice, Card, EmptyState, ErrorState, Field, InlineAlert, Pill, SkeletonRows } from '../components/ui';

/* ------------------------------------------------------------------ */
/* Field value parsing                                                 */
/* ------------------------------------------------------------------ */

type ParsedValue = { ok: true; value: unknown; kind: string } | { ok: false; error: string };

function describeKind(value: unknown): string {
  if (value === null) return 'null';
  if (Array.isArray(value)) return 'list';
  if (typeof value === 'boolean') return 'boolean';
  if (typeof value === 'number') return 'number';
  if (typeof value === 'object') return 'object';
  return 'text';
}

function parseFieldValue(raw: string): ParsedValue {
  const t = raw.trim();
  if (t === '') return { ok: false, error: 'Value cannot be empty.' };
  if (t === 'true') return { ok: true, value: true, kind: 'boolean' };
  if (t === 'false') return { ok: true, value: false, kind: 'boolean' };
  if (t === 'null') return { ok: true, value: null, kind: 'null' };
  const first = t[0];
  if (first === '{' || first === '[') {
    try {
      const value: unknown = JSON.parse(t);
      return { ok: true, value, kind: describeKind(value) };
    } catch {
      return { ok: false, error: 'Looks like JSON but is not valid JSON.' };
    }
  }
  if (first === '"') {
    try {
      return { ok: true, value: JSON.parse(t) as unknown, kind: 'text' };
    } catch {
      return { ok: false, error: 'Unterminated or invalid quoted string.' };
    }
  }
  if (/^-?\d+(\.\d+)?([eE][+-]?\d+)?$/.test(t)) {
    const n = Number(t);
    if (Number.isFinite(n)) return { ok: true, value: n, kind: 'number' };
  }
  return { ok: true, value: t, kind: 'text' };
}

function valueToInput(value: unknown): string {
  if (typeof value === 'string') return value;
  try {
    return JSON.stringify(value) ?? '';
  } catch {
    return String(value);
  }
}

/* ------------------------------------------------------------------ */
/* Panel                                                               */
/* ------------------------------------------------------------------ */

type EditorState = { mode: 'create' } | { mode: 'edit'; profile: EconomyProfile };

export function EconomyPanel() {
  const { user } = useSession();
  const { feature: ecoFeature, blocked: ecoBlocked } = useCapability('economy_profiles');
  const canEdit = isAdminRole(user.role) && !ecoBlocked;
  const toast = useToast();
  const state = useAsync<EconomyProfilesResponse>((signal) => api<unknown>('/api/economy/profiles', { signal }).then(normalizeProfiles), []);
  const profiles = useMemo(() => state.data?.profiles ?? [], [state.data]);
  const activeId = state.data?.active_profile_id ?? null;

  const [selectedId, setSelectedId] = useState<string | null>(null);
  useEffect(() => {
    if (profiles.length === 0) {
      setSelectedId(null);
      return;
    }
    if (!selectedId || !profiles.some((p) => p.id === selectedId)) {
      const preferred = activeId && profiles.some((p) => p.id === activeId) ? activeId : profiles[0].id;
      setSelectedId(preferred);
    }
  }, [profiles, activeId, selectedId]);

  const selected = profiles.find((p) => p.id === selectedId) ?? null;

  const [editor, setEditor] = useState<EditorState | null>(null);
  const [activateTarget, setActivateTarget] = useState<EconomyProfile | null>(null);
  const [activating, setActivating] = useState(false);
  const [activateError, setActivateError] = useState<string | null>(null);
  const [deactivateTarget, setDeactivateTarget] = useState<EconomyProfile | null>(null);
  const [deactivating, setDeactivating] = useState(false);
  const [deactivateError, setDeactivateError] = useState<string | null>(null);

  const reload = (silent = true) => state.reload(silent);

  const activate = async () => {
    if (!activateTarget || activating) return;
    setActivating(true);
    setActivateError(null);
    try {
      await api<unknown>(`/api/economy/profiles/${encodeURIComponent(activateTarget.id)}/activate`, {
        method: 'POST',
        body: { confirm: 'ACTIVATE PROFILE' },
      });
      toast.push(
        `“${activateTarget.name}” is now recorded as the active profile. Stored profiles are not yet applied by the server in v1 — every stored field stays inert.`,
        'ok',
        'Profile activated',
      );
      setActivating(false);
      setActivateTarget(null);
      reload(true);
    } catch (err) {
      setActivateError(toApiError(err).message);
      setActivating(false);
    }
  };

  const deactivate = async () => {
    if (!deactivateTarget || deactivating) return;
    setDeactivating(true);
    setDeactivateError(null);
    try {
      await api<unknown>(`/api/economy/profiles/${encodeURIComponent(deactivateTarget.id)}/deactivate`, { method: 'POST', body: {} });
      toast.push('The default profile is active again.', 'ok', 'Profile deactivated');
      setDeactivating(false);
      setDeactivateTarget(null);
      reload(true);
    } catch (err) {
      setDeactivateError(toApiError(err).message);
      setDeactivating(false);
    }
  };

  const listCard = (
    <Card
      eyebrow="Catalog of profiles"
      title="Economy profiles"
      actions={
        <>
          <button type="button" className="btn btn-sm" onClick={() => reload(true)} disabled={state.loading}>
            <Icon name="refresh" size={14} />
            Refresh
          </button>
          <button
            type="button"
            className="btn btn-sm btn-primary"
            onClick={() => setEditor({ mode: 'create' })}
            disabled={!canEdit}
            title={canEdit ? 'Create a new economy profile' : 'Creating profiles requires an owner or admin role.'}
          >
            <Icon name="plus" size={14} />
            New profile
          </button>
        </>
      }
    >
      {state.loading && !state.data ? (
        <SkeletonRows rows={4} />
      ) : state.error && !state.data ? (
        <ErrorState error={state.error} onRetry={() => reload(false)} title="Could not load economy profiles" />
      ) : profiles.length === 0 ? (
        <EmptyState icon="sliders" title="No economy profiles" hint="The server returned no economy profiles. Create one to get started." />
      ) : (
        <>
          {state.error ? (
            <InlineAlert tone="warn" compact>
              Refresh failed — showing the last successful list: {state.error.message}
            </InlineAlert>
          ) : null}
          <div className="profile-list">
            {profiles.map((p) => {
              const isActive = p.id === activeId;
              const isSelected = p.id === selectedId;
              return (
                <button
                  type="button"
                  key={p.id}
                  className={cx('profile-card', isSelected && 'is-selected', isActive && 'is-active')}
                  aria-pressed={isSelected}
                  onClick={() => setSelectedId(p.id)}
                >
                  <span className="profile-card-head">
                    <span className="profile-card-name">{p.name}</span>
                    <span className="pill-row">
                      {isActive ? (
                        <Pill tone="ok" dot>
                          Active
                        </Pill>
                      ) : null}
                      {p.is_default ? <Pill tone="gold">Default</Pill> : null}
                    </span>
                  </span>
                  <span className="profile-card-desc">{p.description || 'No description recorded.'}</span>
                  <span className="profile-card-meta">
                    <span className="mono">v{p.version}</span>
                    <span className="sep">·</span>
                    <span className="mono">{p.id}</span>
                    <span className="sep">·</span>
                    <span>{fmtNumber(p.applied_fields.length, true)} applied</span>
                    <span className="sep">·</span>
                    <span className={p.unsupported_fields.length > 0 ? 'tone-warn-text' : undefined}>{fmtNumber(p.unsupported_fields.length, true)} unsupported</span>
                  </span>
                </button>
              );
            })}
          </div>
          {!canEdit ? (
            <p className="fine-print">
              <Icon name="lock" size={13} /> View only — editing and activation require an owner or admin role.
            </p>
          ) : null}
        </>
      )}
    </Card>
  );

  return (
    <>
      <CapabilityNotice id="economy_profiles" />

      {ecoBlocked ? (
        <InlineAlert tone="warn" icon="ban" compact title="Economy profiles are unavailable in this build">
          {ecoFeature?.note || 'The backend reports the economy profiles capability as unavailable.'}
        </InlineAlert>
      ) : (
        <InlineAlert tone="info" compact icon="info">
          <strong>Stored profiles are not yet applied by the server in v1.</strong> Blueprint stores profiles and records which one is active, but the backend
          reports every stored field as unsupported and never applies them to gameplay.
        </InlineAlert>
      )}

      <div className="grid grid-economy">
        <div className="stack">{listCard}</div>
        <div className="stack">
          {selected ? (
            <ProfileDetail
              profile={selected}
              activeId={activeId}
              canEdit={canEdit}
              onEdit={() => setEditor({ mode: 'edit', profile: selected })}
              onActivate={() => {
                setActivateError(null);
                setActivateTarget(selected);
              }}
              onDeactivate={() => {
                setDeactivateError(null);
                setDeactivateTarget(selected);
              }}
            />
          ) : (
            <Card eyebrow="Profile details" title="Nothing selected">
              <EmptyState compact icon="sliders" title="Select a profile" hint="Choose an economy profile on the left to inspect its fields and activation status." />
            </Card>
          )}
        </div>
      </div>

      {editor ? (
        <ProfileEditorDialog
          mode={editor.mode}
          profile={editor.mode === 'edit' ? editor.profile : null}
          onClose={() => setEditor(null)}
          onSaved={(saved) => {
            setEditor(null);
            reload(true);
            if (saved) setSelectedId(saved.id);
          }}
        />
      ) : null}

      <ConfirmDialog
        open={activateTarget !== null}
        eyebrow="Economy profiles"
        title={activateTarget ? `Activate “${activateTarget.name}”?` : 'Activate profile?'}
        confirmWord="ACTIVATE PROFILE"
        confirmLabel="Activate profile"
        busy={activating}
        error={activateError}
        onCancel={() => {
          if (!activating) setActivateTarget(null);
        }}
        onConfirm={() => void activate()}
        size="md"
      >
        {activateTarget ? (
          <div className="stack-sm">
            <p className="confirm-text">
              The active profile id is written to <code className="mono">economy_active.json</code>. Activating does not restart the server, and{' '}
              <strong>stored profiles are not yet applied by the server in v1</strong> — the backend reports every stored field as unsupported, so nothing in this
              profile takes effect in-game yet.
            </p>
            <dl className="kv kv-compact">
              <div className="kv-row">
                <dt>Profile</dt>
                <dd>
                  <span className="mono">{activateTarget.id}</span> · v{activateTarget.version}
                </dd>
              </div>
              <div className="kv-row">
                <dt>Applied fields</dt>
                <dd>{activateTarget.applied_fields.length > 0 ? activateTarget.applied_fields.join(', ') : 'None reported'}</dd>
              </div>
            </dl>
            {activateTarget.unsupported_fields.length > 0 ? (
              <InlineAlert tone="warn" compact icon="alertTriangle" title={`${activateTarget.unsupported_fields.length} field${activateTarget.unsupported_fields.length === 1 ? '' : 's'} will stay inert`}>
                <ul className="plain-list">
                  {activateTarget.unsupported_fields.slice(0, 6).map((u) => (
                    <li key={u.field}>
                      <span className="mono">{u.field}</span> — {u.reason || 'not supported by this server build'}
                    </li>
                  ))}
                  {activateTarget.unsupported_fields.length > 6 ? <li>+{activateTarget.unsupported_fields.length - 6} more…</li> : null}
                </ul>
              </InlineAlert>
            ) : (
              <InlineAlert tone="info" compact icon="info">
                No fields are stored on this profile. Stored profiles are not yet applied by the server in v1.
              </InlineAlert>
            )}
          </div>
        ) : null}
      </ConfirmDialog>

      <ConfirmDialog
        open={deactivateTarget !== null}
        eyebrow="Economy profiles"
        title={deactivateTarget ? `Deactivate “${deactivateTarget.name}”?` : 'Deactivate profile?'}
        confirmWord="DEACTIVATE"
        confirmLabel="Deactivate profile"
        busy={deactivating}
        error={deactivateError}
        onCancel={() => {
          if (!deactivating) setDeactivateTarget(null);
        }}
        onConfirm={() => void deactivate()}
      >
        {deactivateTarget ? (
          <p className="confirm-text">
            Deactivating removes the active profile override and makes the built-in default profile active again. The profile itself stays stored and can be
            re-activated later. Stored profiles remain unapplied by the server in v1.
          </p>
        ) : null}
      </ConfirmDialog>
    </>
  );
}

/* ------------------------------------------------------------------ */
/* Detail                                                              */
/* ------------------------------------------------------------------ */

function ProfileDetail({
  profile,
  activeId,
  canEdit,
  onEdit,
  onActivate,
  onDeactivate,
}: {
  profile: EconomyProfile;
  activeId: string | null;
  canEdit: boolean;
  onEdit: () => void;
  onActivate: () => void;
  onDeactivate: () => void;
}) {
  const isActive = profile.id === activeId;
  return (
    <Card
      eyebrow="Profile"
      title={profile.name}
      actions={
        <>
          <button
            type="button"
            className="btn btn-sm"
            onClick={onEdit}
            disabled={!canEdit}
            title={canEdit ? 'Edit this profile' : 'Editing requires an owner or admin role.'}
          >
            <Icon name="edit" size={14} />
            Edit
          </button>
          {isActive && !profile.is_default ? (
            <button
              type="button"
              className="btn btn-sm"
              onClick={onDeactivate}
              disabled={!canEdit}
              title={canEdit ? 'Return to the default profile' : 'Deactivation requires an owner or admin role.'}
            >
              Deactivate
            </button>
          ) : null}
          {!isActive ? (
            <button
              type="button"
              className="btn btn-sm btn-primary"
              onClick={onActivate}
              disabled={!canEdit}
              title={canEdit ? 'Make this the active profile' : 'Activation requires an owner or admin role.'}
            >
              <Icon name="check" size={14} />
              Activate…
            </button>
          ) : null}
        </>
      }
    >
      <div className="stack-sm">
        <div className="pill-row">
          {isActive ? (
            <Pill tone="ok" dot>
              Active profile
            </Pill>
          ) : (
            <Pill tone="muted" dot>
              Inactive
            </Pill>
          )}
          {profile.is_default ? <Pill tone="gold">Default</Pill> : null}
          <Pill tone="muted" mono>
            v{profile.version}
          </Pill>
        </div>

        {isActive ? (
          <InlineAlert tone="ok" compact icon="check" title="Currently active (stored only in v1)">
            This profile is recorded in <code className="mono">economy_active.json</code>, but stored profiles are not yet applied by the server in v1.
            {profile.is_default ? ' It is the built-in default profile.' : ''}
          </InlineAlert>
        ) : (
          <p className="muted-text">
            Not active. {activeId ? <>The active profile is <code className="mono">{activeId}</code>.</> : 'No active profile is reported by the server.'}
          </p>
        )}

        <p className="profile-desc">{profile.description || 'No description recorded for this profile.'}</p>

        <dl className="kv">
          <div className="kv-row">
            <dt>Profile ID</dt>
            <dd className="mono break-all">{profile.id}</dd>
          </div>
          <div className="kv-row">
            <dt>Created</dt>
            <dd>{profile.created_at_ms ? <>{fmtDateTime(profile.created_at_ms)} <span className="kv-sub">{fmtRelative(profile.created_at_ms)}</span></> : '—'}</dd>
          </div>
          <div className="kv-row">
            <dt>Activated</dt>
            <dd>{profile.activated_at_ms ? <>{fmtDateTime(profile.activated_at_ms)} <span className="kv-sub">{fmtRelative(profile.activated_at_ms)}</span></> : 'Never activated'}</dd>
          </div>
        </dl>

        <div>
          <span className="mini-label">Fields</span>
          <div className="panel-inset">
            {Object.keys(profile.fields).length === 0 ? (
              <span className="dv-empty">This profile defines no fields.</span>
            ) : (
              <DataValue value={profile.fields} />
            )}
          </div>
        </div>

        <div>
          <span className="mini-label">Applied by the server — v1: none reported ({profile.applied_fields.length})</span>
          {profile.applied_fields.length === 0 ? (
            <p className="muted-text small">
              Stored profiles are not yet applied by the server: no fields are reported as applied for this profile. Every stored field is listed as unsupported
              below.
            </p>
          ) : (
            <div className="chip-row">
              {profile.applied_fields.map((f) => (
                <span className="chip chip-ok" key={f}>
                  <Icon name="check" size={12} />
                  <span className="mono">{f}</span>
                </span>
              ))}
            </div>
          )}
        </div>

        <div>
          <span className="mini-label">Stored but not supported ({profile.unsupported_fields.length})</span>
          {profile.unsupported_fields.length === 0 ? (
            <InlineAlert tone="info" compact icon="info">
              This profile stores no fields. Stored profiles are not yet applied by the server in v1.
            </InlineAlert>
          ) : (
            <div className="stack-sm">
              <InlineAlert tone="warn" compact icon="alertTriangle" title="These fields are stored only — not applied by the server">
                Stored profiles are not yet applied by the server in v1; every stored field is reported as unsupported and never takes effect.
              </InlineAlert>
              <div className="table-wrap">
                <table className="table table-compact">
                  <thead>
                    <tr>
                      <th scope="col">Field</th>
                      <th scope="col">Reason</th>
                    </tr>
                  </thead>
                  <tbody>
                    {profile.unsupported_fields.map((u) => (
                      <tr key={u.field}>
                        <td className="mono">{u.field}</td>
                        <td>{u.reason || 'Not supported by this server build.'}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}
        </div>

        <p className="fine-print">
          <strong>Stored profiles are not yet applied by the server in v1.</strong> The backend reports every field as unsupported (applied fields are always empty)
          and never silently treats a stored value as effective.
        </p>
      </div>
    </Card>
  );
}

/* ------------------------------------------------------------------ */
/* Editor dialog                                                       */
/* ------------------------------------------------------------------ */

interface FieldRow {
  keyId: number;
  key: string;
  value: string;
}

function ProfileEditorDialog({
  mode,
  profile,
  onClose,
  onSaved,
}: {
  mode: 'create' | 'edit';
  profile: EconomyProfile | null;
  onClose: () => void;
  onSaved: (saved: EconomyProfile | null) => void;
}) {
  const toast = useToast();
  const [name, setName] = useState(profile?.name ?? '');
  const [description, setDescription] = useState(profile?.description ?? '');
  const seq = useRef(0);
  const [rows, setRows] = useState<FieldRow[]>(() => {
    if (!profile) return [{ keyId: 1, key: '', value: '' }];
    seq.current = Object.keys(profile.fields).length;
    return Object.entries(profile.fields).map(([k, v], i) => ({ keyId: i + 1, key: k, value: valueToInput(v) }));
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const nameId = useId();
  const descriptionId = useId();

  const addRow = () => {
    seq.current += 1;
    setRows((prev) => [...prev, { keyId: seq.current, key: '', value: '' }]);
  };
  const removeRow = (keyId: number) => setRows((prev) => prev.filter((r) => r.keyId !== keyId));
  const setRow = (keyId: number, patch: Partial<FieldRow>) => setRows((prev) => prev.map((r) => (r.keyId === keyId ? { ...r, ...patch } : r)));

  const activeRows = rows.filter((r) => r.key.trim() !== '' || r.value.trim() !== '');
  const issues: string[] = [];
  if (!name.trim()) issues.push('Profile name is required.');
  else if (name.trim().length > 64) issues.push('Profile name must be at most 64 characters.');
  const seen = new Set<string>();
  for (const r of activeRows) {
    const key = r.key.trim();
    if (!key) {
      issues.push('Every field row needs a key (or remove the row).');
      continue;
    }
    if (!/^[a-zA-Z0-9_.-]+$/.test(key)) issues.push(`Field key “${key}” may only use letters, digits, underscores, dots or hyphens.`);
    if (seen.has(key)) issues.push(`Duplicate field key “${key}”.`);
    seen.add(key);
    const parsed = parseFieldValue(r.value);
    if (!parsed.ok) issues.push(`Field “${key}”: ${parsed.error}`);
  }

  const submit = async () => {
    if (busy) return;
    if (issues.length > 0) {
      setError(issues[0]);
      return;
    }
    const fields: Record<string, unknown> = {};
    for (const r of activeRows) {
      const parsed = parseFieldValue(r.value);
      if (parsed.ok) fields[r.key.trim()] = parsed.value;
    }
    setBusy(true);
    setError(null);
    try {
      const body = { name: name.trim(), description: description.trim(), fields };
      const raw =
        mode === 'create'
          ? await api<unknown>('/api/economy/profiles', { method: 'POST', body })
          : await api<unknown>(`/api/economy/profiles/${encodeURIComponent(profile?.id ?? '')}`, { method: 'PUT', body });
      const obj = raw && typeof raw === 'object' ? (raw as { profile?: unknown }) : null;
      const candidate = obj && obj.profile && typeof obj.profile === 'object' ? obj.profile : raw;
      const rec = candidate && typeof candidate === 'object' ? (candidate as { id?: unknown; name?: unknown }) : null;
      const saved = rec && (typeof rec.id === 'string' || typeof rec.name === 'string') ? normalizeProfile(candidate) : null;
      setBusy(false);
      if (saved && saved.unsupported_fields.length > 0) {
        toast.push(
          `${saved.unsupported_fields.length} field${saved.unsupported_fields.length === 1 ? ' is' : 's are'} stored but not supported by this server build — they stay inert.`,
          'warn',
          mode === 'create' ? 'Profile created' : 'Profile updated',
        );
      } else {
        toast.push(`Profile “${name.trim()}” ${mode === 'create' ? 'created' : 'updated'}.`, 'ok', mode === 'create' ? 'Profile created' : 'Profile updated');
      }
      onSaved(saved);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : toApiError(err).message);
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onClose={() => {
        if (!busy) onClose();
      }}
      dismissible={!busy}
      variant="drawer"
      size="lg"
      eyebrow="Economy profiles"
      title={mode === 'create' ? 'New economy profile' : `Edit “${profile?.name ?? ''}”`}
      footer={
        <>
          <span className="drawer-foot-note">Stored only in v1 — fields are saved as JSON but not applied by the server.</span>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button type="button" className="btn btn-primary" onClick={() => void submit()} disabled={busy || issues.length > 0} title={issues[0] ?? 'Save profile'}>
            {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="check" size={15} />}
            {busy ? 'Saving…' : mode === 'create' ? 'Create profile' : 'Save profile'}
          </button>
        </>
      }
    >
      <div className="form-stack">
        <InlineAlert tone="info" compact icon="info">
          Profiles are stored for the record only in v1: the server reports every field as unsupported and does not apply stored profiles to gameplay. After
          saving, each field is listed under <strong>unsupported</strong> on the profile.
        </InlineAlert>

        {mode === 'edit' && profile ? (
          profile.unsupported_fields.length > 0 ? (
            <InlineAlert tone="warn" compact title={`Current unsupported fields (${profile.unsupported_fields.length})`}>
              {profile.unsupported_fields.map((u) => u.field).join(', ')}
            </InlineAlert>
          ) : (
            <InlineAlert tone="info" compact icon="info">
              No fields are stored on this profile. Stored profiles are not yet applied by the server in v1.
            </InlineAlert>
          )
        ) : null}

        <Field label="Name" htmlFor={nameId} required hint="1–64 characters." error={name.trim().length > 64 ? 'Name must be at most 64 characters.' : undefined}>
          <input id={nameId} className="input" type="text" value={name} onChange={(e) => setName(e.target.value)} maxLength={64} placeholder="e.g. Tuned vitality economy" autoComplete="off" data-autofocus />
        </Field>

        <Field label="Description" htmlFor={descriptionId}>
          <textarea id={descriptionId} className="textarea" rows={2} value={description} onChange={(e) => setDescription(e.target.value)} maxLength={400} placeholder="What does this profile change, and why?" />
        </Field>

        <div>
          <div className="field-label">
            Fields <span className="field-count">{activeRows.length}</span>
          </div>
          {rows.length === 0 ? (
            <p className="muted-text small">No fields yet. A profile with no fields is valid but has no effect.</p>
          ) : (
            <ul className="field-rows">
              {rows.map((row) => {
                const parsed = row.value.trim() === '' ? null : parseFieldValue(row.value);
                return (
                  <li className="field-row" key={row.keyId}>
                    <input
                      className="input mono input-sm field-key"
                      type="text"
                      value={row.key}
                      onChange={(e) => setRow(row.keyId, { key: e.target.value })}
                      placeholder="field_name"
                      aria-label="Field key"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <input
                      className={cx('input mono input-sm field-value', parsed && !parsed.ok && 'is-invalid')}
                      type="text"
                      value={row.value}
                      onChange={(e) => setRow(row.keyId, { value: e.target.value })}
                      placeholder="value — number, true/false, JSON list/object, or text"
                      aria-label="Field value"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <span className="field-type" title="Value type as parsed for storage">
                      {parsed ? (parsed.ok ? parsed.kind : 'invalid') : 'empty'}
                    </span>
                    <button type="button" className="icon-btn" onClick={() => removeRow(row.keyId)} aria-label="Remove field row">
                      <Icon name="trash" size={14} />
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
          <div className="base-reward-actions">
            <button type="button" className="btn btn-sm" onClick={addRow}>
              <Icon name="plus" size={14} />
              Add field
            </button>
          </div>
          <p className="fine-print">Values: numbers stay numbers, <code className="mono">true</code>/<code className="mono">false</code> become booleans, JSON lists or objects are stored as JSON, everything else is text.</p>
        </div>

        {issues.length > 0 ? (
          <InlineAlert tone="warn" compact title="Fix before saving">
            <ul className="plain-list">
              {issues.slice(0, 5).map((m, i) => (
                <li key={i}>{m}</li>
              ))}
            </ul>
          </InlineAlert>
        ) : null}
        {error ? (
          <InlineAlert tone="danger" compact title="The server rejected the profile">
            {error}
          </InlineAlert>
        ) : null}
      </div>
    </Modal>
  );
}
