import { useCallback, useEffect, useMemo, useState } from 'react';
import { api, toApiError } from '../api';
import type { ApiError } from '../api';
import { cx, fmtDateTime, fmtNumber, text } from '../format';
import { navigate } from '../router';
import { Icon } from '../components/Icons';
import { EntitySelector, EntityThumb, RarityTag } from '../components/EntitySelector';
import { MailPostcard } from '../components/MailPostcard';
import type { MailTileItem } from '../components/MailPostcard';
import type { EntitySelection } from '../components/EntitySelector';
import { PageHeader } from '../components/ui';

interface WmAttachment {
  item_id: string;
  count: number;
  entity_id?: string;
  rarity?: number | null;
  equipment_level?: number | null;
  variant_label?: string;
  display_name?: string;
  icon_url?: string | null;
  category?: string | null;
}

interface TemplateBody {
  sender?: string;
  subject?: string;
  body?: string;
  attachments?: WmAttachment[];
}

interface Revision {
  revision: number;
  template: TemplateBody;
  activated_at_ms?: number;
  activated_by?: string;
}

interface WmState {
  schema?: number;
  enabled?: boolean;
  active?: Revision | null;
  draft?: TemplateBody | null;
  revisions?: Revision[];
  next_revision?: number;
  stats?: {
    automatic_delivered?: number;
    automatic_claimed?: number;
    automatic_unclaimed?: number;
    test_delivered?: number;
    automatic?: Record<string, unknown>[];
    tests?: Record<string, unknown>[];
  };
  audit?: Record<string, unknown>[];
  persistence?: Record<string, unknown>;
  database_mode?: boolean;
}

interface ResolvedAttachment {
  name?: string;
  entity_name?: string;
  icon_url?: string | null;
  rarity?: number | null;
  equipment_level?: number | null;
  slot_label?: string | null;
  reward_class?: string | null;
  category?: string | null;
  special_acquisition?: boolean;
}

interface RawLookup {
  variant?: {
    display_name?: string;
    name?: string;
    icon_url?: string | null;
    rarity?: number | null;
    equipment_level?: number | null;
    slot_label?: string | null;
    reward_class?: string | null;
    character_id?: string | null;
  } | null;
  entity?: { display_name?: string; name?: string; icon_url?: string | null; category?: string } | null;
}

function cloneTemplate(t?: TemplateBody | null): { sender: string; subject: string; body: string; attachments: WmAttachment[] } {
  return {
    sender: t?.sender ?? '',
    subject: t?.subject ?? '',
    body: t?.body ?? '',
    attachments: Array.isArray(t?.attachments) ? t!.attachments!.map((a) => ({ ...a, item_id: text(a.item_id) })) : [],
  };
}

export function WelcomeMailPage() {
  const [state, setState] = useState<WmState | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<ApiError | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [sender, setSender] = useState('');
  const [subject, setSubject] = useState('');
  const [body, setBody] = useState('');
  const [attachments, setAttachments] = useState<WmAttachment[]>([]);
  const [resolved, setResolved] = useState<Record<string, ResolvedAttachment>>({});
  const [selectorOpen, setSelectorOpen] = useState(false);
  const [capError, setCapError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [draftLoaded, setDraftLoaded] = useState(false);
  const [accounts, setAccounts] = useState<string[]>([]);
  const [testAccount, setTestAccount] = useState('');
  const [testSource, setTestSource] = useState<'draft' | 'active'>('draft');
  const [testConfirm, setTestConfirm] = useState('');
  const [activateConfirm, setActivateConfirm] = useState('');
  const [disableConfirm, setDisableConfirm] = useState('');
  const [enableConfirm, setEnableConfirm] = useState('');
  const [testResult, setTestResult] = useState<Record<string, unknown> | null>(null);

  const applyState = useCallback((next: WmState) => {
    setState(next);
    if (!draftLoaded) {
      const tpl = cloneTemplate(next.draft ?? next.active?.template);
      setSender(tpl.sender);
      setSubject(tpl.subject);
      setBody(tpl.body);
      setAttachments(tpl.attachments);
      setDraftLoaded(true);
    }
  }, [draftLoaded]);

  const reload = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const next = await api<WmState>('/api/mail/welcome');
      applyState(next);
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setLoading(false);
    }
  }, [applyState]);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    api<{ accounts?: string[] }>('/api/mail/options')
      .then((r) => {
        const list = (r.accounts ?? []).filter((a) => a !== 'all');
        setAccounts(list);
        if (list.length > 0 && !testAccount) setTestAccount(list[0]);
      })
      .catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Resolve attachment labels/icons for existing draft attachments (and ones
  // added before a selector metadata cache was available).
  useEffect(() => {
    let cancelled = false;
    const missing = attachments
      .map((a) => text(a.item_id))
      .filter((id) => id && !resolved[id]);
    if (missing.length === 0) return;
    void (async () => {
      const updates: Record<string, ResolvedAttachment> = {};
      for (const id of missing.slice(0, 20)) {
        try {
          const r = await api<RawLookup>(`/api/catalog/raw/${encodeURIComponent(id)}`);
          if (cancelled) return;
          const v = r.variant;
          const e = r.entity;
          updates[id] = {
            name: (v?.display_name || v?.name || e?.display_name || e?.name || `Item ${id}`).toString(),
            entity_name: e?.display_name || e?.name || undefined,
            icon_url: v?.icon_url ?? e?.icon_url ?? null,
            rarity: v?.rarity ?? null,
            equipment_level: v?.equipment_level ?? null,
            slot_label: v?.slot_label ?? null,
            reward_class: v?.reward_class ?? null,
            category: e?.category ?? null,
            special_acquisition: v?.reward_class === 'character_acquisition' || Boolean(v?.character_id),
          };
        } catch {
          updates[id] = { name: `Item ${id}` };
        }
      }
      if (!cancelled && Object.keys(updates).length > 0) {
        setResolved((prev) => ({ ...prev, ...updates }));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [attachments, resolved]);

  const selectionToWmAttachment = (sel: EntitySelection): WmAttachment => ({
    item_id: sel.item_id,
    count: sel.special_acquisition ? 1 : sel.count,
    entity_id: sel.entity_id,
    rarity: sel.rarity ?? null,
    equipment_level: sel.equipment_level ?? null,
    variant_label: sel.variant_label,
    display_name: sel.display_name,
    icon_url: sel.icon_url ?? null,
    category: sel.category ?? (sel.special_acquisition ? 'character_acquisition' : null),
  });

  const mergeWmAttachments = (entries: WmAttachment[], selections: EntitySelection[]) => {
    setAttachments((prev) => {
      const next = [...prev];
      for (const entry of entries) {
        const i = next.findIndex((a) => text(a.item_id) === text(entry.item_id));
        if (i >= 0) next[i] = { ...next[i], ...entry };
        else next.push(entry);
      }
      return next;
    });
    setResolved((prev) => {
      const next = { ...prev };
      for (const sel of selections) {
        next[text(sel.item_id)] = {
          name: sel.display_name,
          icon_url: sel.icon_url ?? null,
          rarity: sel.rarity ?? null,
          equipment_level: sel.equipment_level ?? null,
          reward_class: sel.reward_class ?? null,
          category: sel.category ?? null,
          special_acquisition: sel.special_acquisition,
        };
      }
      return next;
    });
  };

  const countNewWmIds = (entries: WmAttachment[]): number => {
    const current = new Set(attachments.map((a) => text(a.item_id)));
    const fresh = new Set<string>();
    for (const entry of entries) {
      const id = text(entry.item_id);
      if (!current.has(id)) fresh.add(id);
    }
    return fresh.size;
  };

  const onSelectAttachment = (sel: EntitySelection) => {
    const entry = selectionToWmAttachment(sel);
    if (attachments.length + countNewWmIds([entry]) > 20) {
      setCapError('Welcome Mail supports at most 20 attachments; adding this item would exceed the limit.');
      setSelectorOpen(false);
      setTestResult(null);
      return;
    }
    setCapError(null);
    mergeWmAttachments([entry], [sel]);
    setSelectorOpen(false);
    setTestResult(null);
  };

  const onSelectAttachmentBatch = (selections: EntitySelection[]) => {
    if (selections.length === 0) return;
    const entries = selections.map(selectionToWmAttachment);
    if (attachments.length + countNewWmIds(entries) > 20) {
      setCapError('Welcome Mail supports at most 20 attachments; adding this set would exceed the limit.');
      setSelectorOpen(false);
      setTestResult(null);
      return;
    }
    setCapError(null);
    mergeWmAttachments(entries, selections);
    setSelectorOpen(false);
    setTestResult(null);
  };

  const removeAttachment = (id: string) => {
    setAttachments((prev) => prev.filter((a) => text(a.item_id) !== id));
    setCapError(null);
  };
  useEffect(() => {
    // Any attachment list change (including removal) invalidates the old cap
    // warning; a fresh attempt recomputes the limit.
    setCapError(null);
  }, [attachments.length]);
  const setCount = (id: string, count: number) => {
    setAttachments((prev) => prev.map((a) => (text(a.item_id) === id ? { ...a, count: Math.max(1, Math.floor(count || 1)) } : a)));
  };

  const run = async (label: string, fn: () => Promise<void>) => {
    if (busy) return;
    setBusy(label);
    setNotice(null);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(null);
    }
  };

  const saveDraft = () =>
    run('save', async () => {
      const res = await api<{ state: WmState }>('/api/mail/welcome/draft', {
        method: 'PUT',
        body: {
          sender: sender.trim(),
          subject: subject.trim(),
          body,
          attachments: attachments.map((a) => ({
            item_id: a.item_id,
            count: a.count,
            entity_id: a.entity_id,
            rarity: a.rarity,
            equipment_level: a.equipment_level,
            variant_label: a.variant_label,
          })),
        },
      });
      setState(res.state);
      setNotice('Draft saved. The active template is unchanged until you activate a revision.');
    });

  const activate = () =>
    run('activate', async () => {
      const res = await api<{ state: WmState }>('/api/mail/welcome/activate', {
        method: 'POST',
        body: { confirm: 'ACTIVATE WELCOME MAIL' },
      });
      setState(res.state);
      setActivateConfirm('');
      const latest = res.state.active;
      setNotice(`Revision ${latest?.revision ?? '?'} activated and enabled. Drawn snapshot applies to subsequent eligible registrations only.`);
    });

  const disable = () =>
    run('disable', async () => {
      const res = await api<{ state: WmState }>('/api/mail/welcome/disable', {
        method: 'POST',
        body: { confirm: 'DISABLE WELCOME MAIL' },
      });
      setState(res.state);
      setDisableConfirm('');
      setNotice('Welcome Mail disabled. Existing delivered mail is preserved; new registrations receive no automatic entitlement while disabled.');
    });

  const enable = () =>
    run('enable', async () => {
      const res = await api<{ state: WmState }>('/api/mail/welcome/enable', {
        method: 'POST',
        body: { confirm: 'ENABLE WELCOME MAIL' },
      });
      setState(res.state);
      setEnableConfirm('');
      setNotice('Welcome Mail enabled for the current active revision.');
    });

  const sendTest = () =>
    run('test', async () => {
      const res = await api<Record<string, unknown>>('/api/mail/welcome/test', {
        method: 'POST',
        body: { account: testAccount, confirm: 'SEND TEST WELCOME MAIL', source: testSource },
      });
      setTestResult(res);
      setTestConfirm('');
      setNotice('Test delivery queued through Sparrow Post as a distinguishable [Test] mail.');
      const next = await api<WmState>('/api/mail/welcome');
      setState(next);
    });

  const active = state?.active ?? null;
  const stats = state?.stats;
  const draftDirty = useMemo(() => {
    const base = cloneTemplate(state?.draft ?? state?.active?.template);
    return (
      base.sender !== sender ||
      base.subject !== subject ||
      base.body !== body ||
      JSON.stringify(base.attachments.map((a) => ({ id: text(a.item_id), count: a.count }))) !==
        JSON.stringify(attachments.map((a) => ({ id: text(a.item_id), count: a.count })))
    );
  }, [state, sender, subject, body, attachments]);

  const previewTiles: MailTileItem[] = attachments.map((a) => {
    const id = text(a.item_id);
    const info = resolved[id];
    const special = Boolean(info?.special_acquisition || a.entity_id?.startsWith('char:'));
    return {
      item_id: id,
      name: info?.name ?? a.display_name ?? a.variant_label ?? `Item ${id}`,
      category: info?.category ?? a.category ?? (special ? 'character acquisition' : null),
      rarity: info?.rarity ?? a.rarity ?? null,
      count: special ? 1 : a.count,
      icon_url: info?.icon_url ?? a.icon_url ?? null,
    };
  });

  if (loading && !state) {
    return (
      <div className="sparrow-page wm-panel">
        <PageHeader eyebrow={null} title="Welcome Mail" description="Automatic new-player onboarding mail configured in Sparrow Post." />
        <p className="canon-muted">Loading Welcome Mail configuration…</p>
      </div>
    );
  }

  return (
    <div className="sparrow-page wm-panel">
      <PageHeader
        eyebrow={null}
        title="Welcome Mail"
        description="Automatic onboarding mail for newly registered accounts. Drafts never affect the active template; activation is explicit and every delivered mail keeps its own immutable snapshot."
        actions={
          <div className="canon-actions">
            <button type="button" className="btn btn-sm" onClick={() => navigate('sparrow')}>
              <Icon name="arrowLeft" size={14} /> Sparrow Post
            </button>
            <button type="button" className="btn btn-sm" onClick={() => void reload()} disabled={loading}>
              <Icon name="refresh" size={14} /> Refresh
            </button>
          </div>
        }
      />

      {error ? <div className="inline-alert warn" role="alert">{error.message}</div> : null}
      {notice ? <div className="inline-alert info" role="status">{notice}</div> : null}

      <div className="wm-stat-grid">
        <div className="wm-stat"><b>{state?.enabled ? 'Enabled' : 'Disabled'}</b><span>Automatic delivery state</span></div>
        <div className="wm-stat"><b>{active ? `Revision ${active.revision}` : 'None'}</b><span>Active template revision</span></div>
        <div className="wm-stat"><b>{fmtNumber(stats?.automatic_delivered ?? 0, true)}</b><span>Automatic deliveries</span></div>
        <div className="wm-stat"><b>{fmtNumber(stats?.automatic_claimed ?? 0, true)}</b><span>Automatic claims</span></div>
        <div className="wm-stat"><b>{fmtNumber(stats?.test_delivered ?? 0, true)}</b><span>Test deliveries</span></div>
      </div>

      <div className="wm-grid">
        <div className="wm-card">
          <h3>Draft template</h3>
          <div className="wm-form">
            <label>
              Sender name (optional)
              <input value={sender} onChange={(e) => setSender(e.target.value)} maxLength={80} placeholder="Operations Team" />
            </label>
            <label>
              Subject
              <input value={subject} onChange={(e) => setSubject(e.target.value)} maxLength={200} placeholder="Welcome to Silver Palace" />
            </label>
            <label>
              Message body
              <textarea value={body} onChange={(e) => setBody(e.target.value)} maxLength={5000} placeholder="Write the onboarding message…" />
            </label>
            <div className="wm-attach-grow">
              <div className="canon-actions" style={{ marginBottom: 6 }}>
                <span className="mini-label">Reward attachments ({attachments.length}/20)</span>
                <button
                  type="button"
                  className="btn btn-sm btn-primary"
                  onClick={() => {
                    setCapError(null);
                    setSelectorOpen(true);
                  }}
                >
                  <Icon name="plus" size={14} /> Add from canonical selector
                </button>
              </div>
              {capError ? <div className="inline-alert warn" role="alert">{capError}</div> : null}
              {attachments.length === 0 ? (
                <p className="canon-muted" style={{ margin: 0 }}>No attachments. A Welcome Mail may contain only the message body.</p>
              ) : (
                <ul className="wm-attach-list">
                  {attachments.map((a) => {
                    const id = text(a.item_id);
                    const info = resolved[id] ?? {
                      name: a.display_name || a.variant_label || `Item ${id}`,
                      icon_url: a.icon_url ?? null,
                      rarity: a.rarity ?? null,
                      equipment_level: a.equipment_level ?? null,
                    };
                    const special = Boolean(info.special_acquisition || a.entity_id?.startsWith('char:'));
                    return (
                      <li className="wm-attach-row" key={id}>
                        <EntityThumb iconUrl={info.icon_url} name={info.name} rarity={info.rarity} size="sm" />
                        <span className="wm-attach-grow">
                          <span style={{ display: 'block', fontWeight: 600 }}>{info.name}</span>
                          <span className="canon-muted">
                            {info.rarity !== null && info.rarity !== undefined ? <RarityTag rarity={info.rarity} /> : null}{' '}
                            {info.equipment_level !== null && info.equipment_level !== undefined ? `Lv ${info.equipment_level} · ` : ''}
                            {special ? 'Character acquisition · quantity 1 · ' : ''}
                            Raw <span className="mono">{id}</span>
                          </span>
                        </span>
                        <input
                          type="number"
                          className="input"
                          style={{ width: 72 }}
                          min={1}
                          max={special ? 1 : 9999}
                          value={a.count}
                          disabled={special}
                          onChange={(e) => setCount(id, Number(e.target.value))}
                          aria-label={`Quantity for ${info.name}`}
                        />
                        <button type="button" className="icon-btn" onClick={() => removeAttachment(id)} aria-label={`Remove ${info.name}`} title="Remove attachment">
                          <Icon name="close" size={14} />
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
            <div className="wm-actions">
              <button type="button" className="btn btn-primary" onClick={() => void saveDraft()} disabled={busy !== null || !subject.trim()}>
                <Icon name="check" size={14} /> {busy === 'save' ? 'Saving…' : 'Save draft'}
              </button>
              <span className="canon-muted">{draftDirty ? 'Unsaved draft changes — active template is unaffected.' : 'Draft matches saved state.'}</span>
            </div>
          </div>
        </div>

        <div className="wm-card">
          <h3>Live mail preview</h3>
          <div className="wm-live-preview">
            <MailPostcard
              subject={subject}
              body={body}
              recipientLine="To · Newly registered accounts (automatic, once per account)"
              senderLine={`From · ${sender.trim() || 'Operations Team'}`}
              timeLine="Draft preview · not sent"
              attachments={previewTiles}
              footerLeft={`Automatic delivery on successful registration · once per account${state?.enabled ? ' · automatic delivery currently enabled' : ' · automatic delivery currently disabled'}`}
              sealTitle="Draft preview only — nothing is sealed or delivered from this preview"
              sealLine="Draft preview"
              sealSub="NOT SENT"
              ariaLabel="Welcome Mail draft preview"
            />
            <p className="canon-muted wm-postcard-note">
              This preview shows the draft as it would render after activation. It does not imply the draft is activated, queued, sealed or delivered.
              Trigger: successful registration of a brand-new account. Existing accounts are not eligible; reconnect, relog and restart do not duplicate delivery.
            </p>
          </div>
        </div>
      </div>

      <div className="wm-grid">
        <div className="wm-card">
          <h3>Activation &amp; state</h3>
          <div className="wm-meta-list">
            <span>
              Status: <span className={cx('status-token', state?.enabled ? 'is-running' : 'is-stopped')}>{state?.enabled ? 'Enabled' : 'Disabled'}</span>
            </span>
            <span>
              Active revision: {active ? `#${active.revision} · activated ${active.activated_at_ms ? fmtDateTime(active.activated_at_ms) : '—'} by ${active.activated_by ?? '—'}` : 'None'}
            </span>
            <span>Draft saved: {state?.draft?.subject ? `"${state.draft.subject}"` : 'none'}</span>
          </div>
          <div className="wm-confirm-row" style={{ marginTop: 10 }}>
            <input
              className="input"
              value={activateConfirm}
              onChange={(e) => setActivateConfirm(e.target.value)}
              placeholder="Type ACTIVATE WELCOME MAIL"
              aria-label="Activation confirmation text"
            />
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy !== null || activateConfirm !== 'ACTIVATE WELCOME MAIL' || !state?.draft?.subject}
              onClick={() => void activate()}
            >
              {busy === 'activate' ? 'Activating…' : 'Activate draft as new revision'}
            </button>
          </div>
          {state?.enabled ? (
            <div className="wm-confirm-row" style={{ marginTop: 8 }}>
              <input
                className="input"
                value={disableConfirm}
                onChange={(e) => setDisableConfirm(e.target.value)}
                placeholder="Type DISABLE WELCOME MAIL"
                aria-label="Disable confirmation text"
              />
              <button type="button" className="btn btn-ghost" disabled={busy !== null || disableConfirm !== 'DISABLE WELCOME MAIL'} onClick={() => void disable()}>
                {busy === 'disable' ? 'Disabling…' : 'Disable automatic delivery'}
              </button>
            </div>
          ) : active ? (
            <div className="wm-confirm-row" style={{ marginTop: 8 }}>
              <input
                className="input"
                value={enableConfirm}
                onChange={(e) => setEnableConfirm(e.target.value)}
                placeholder="Type ENABLE WELCOME MAIL"
                aria-label="Enable confirmation text"
              />
              <button type="button" className="btn btn-primary" disabled={busy !== null || enableConfirm !== 'ENABLE WELCOME MAIL'} onClick={() => void enable()}>
                {busy === 'enable' ? 'Enabling…' : 'Enable active revision'}
              </button>
            </div>
          ) : null}
          <p className="canon-muted" style={{ marginTop: 8 }}>
            Activating a draft creates an immutable revision. Previously delivered mail keeps its original snapshot; future eligible registrations receive the newly activated revision.
          </p>
        </div>

        <div className="wm-card">
          <h3>Test delivery</h3>
          <div className="wm-form">
            <label>
              Tester account
              <select className="select wm-select" value={testAccount} onChange={(e) => setTestAccount(e.target.value)}>
                {accounts.length === 0 ? <option value="">No staged accounts</option> : null}
                {accounts.map((a) => <option key={a} value={a}>{a}</option>)}
              </select>
            </label>
            <label>
              Template source
              <select className="select wm-select" value={testSource} onChange={(e) => setTestSource(e.target.value as 'draft' | 'active')}>
                <option value="draft">Current draft (before activation)</option>
                <option value="active">Active revision{active ? ` #${active.revision}` : ''}</option>
              </select>
            </label>
            <div className="wm-confirm-row">
              <input
                className="input"
                value={testConfirm}
                onChange={(e) => setTestConfirm(e.target.value)}
                placeholder="Type SEND TEST WELCOME MAIL"
                aria-label="Test delivery confirmation text"
              />
              <button
                type="button"
                className="btn btn-primary"
                disabled={busy !== null || !testAccount || testConfirm !== 'SEND TEST WELCOME MAIL'}
                onClick={() => void sendTest()}
              >
                {busy === 'test' ? 'Sending test…' : 'Send test delivery'}
              </button>
            </div>
            <p className="canon-muted" style={{ margin: 0 }}>
              Test mail uses the normal Sparrow Post queue with a <span className="mono">[Test]</span> subject prefix and a <span className="mono">welcome_test_</span> batch id. It never creates an automatic registration entitlement and duplicate character ownership is rejected by the backend.
            </p>
            {testResult ? (
              <div className="canon-section" role="status">
                <h4>Test queued</h4>
                <div className="canon-muted">
                  Mail ID <span className="mono">{text(testResult.mail_id)}</span> · batch <span className="mono">{text(testResult.batch_id)}</span> · subject "{text(testResult.subject)}"
                </div>
              </div>
            ) : null}
          </div>
        </div>
      </div>

      <div className="wm-grid">
        <div className="wm-card">
          <h3>Revision history</h3>
          {!state?.revisions?.length ? (
            <p className="canon-muted" style={{ margin: 0 }}>No revisions have been activated yet.</p>
          ) : (
            <ul className="wm-rev-list">
              {[...(state.revisions ?? [])].reverse().map((r) => (
                <li key={r.revision}>
                  <span>
                    <b className="mono">#{r.revision}</b> · {r.template?.subject || '(no subject)'} · {(r.template?.attachments ?? []).length} attachment{(r.template?.attachments ?? []).length === 1 ? '' : 's'}
                  </span>
                  <span>{r.activated_at_ms ? fmtDateTime(r.activated_at_ms) : '—'} · {r.activated_by ?? '—'}</span>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="wm-card">
          <h3>Delivery &amp; claim history</h3>
          <div className="canon-table-wrap">
            <table className="canon-raw-table">
              <thead>
                <tr><th>Mail</th><th>Account</th><th>Mode</th><th>Revision</th><th>Delivered</th><th>Claimed</th></tr>
              </thead>
              <tbody>
                {(stats?.automatic ?? []).map((d, i) => (
                  <tr key={`a-${i}`}>
                    <td className="mono">{text(d.mail_id)}</td>
                    <td>{text(d.account)}</td>
                    <td>automatic</td>
                    <td>{text(d.template_revision ?? '—')}</td>
                    <td>{d.created_at_ms ? fmtDateTime(Number(d.created_at_ms)) : '—'}</td>
                    <td>{d.claimed_at_ms ? fmtDateTime(Number(d.claimed_at_ms)) : 'Unclaimed'}</td>
                  </tr>
                ))}
                {(stats?.tests ?? []).map((d, i) => (
                  <tr key={`t-${i}`}>
                    <td className="mono">{text(d.mail_id)}</td>
                    <td>{text(d.account)}</td>
                    <td>test</td>
                    <td>{text(d.source ?? 'draft')}</td>
                    <td>{d.created_at_ms ? fmtDateTime(Number(d.created_at_ms)) : '—'}</td>
                    <td>via Sparrow Post</td>
                  </tr>
                ))}
                {(stats?.automatic ?? []).length === 0 && (stats?.tests ?? []).length === 0 ? (
                  <tr><td colSpan={6} className="canon-muted">No Welcome Mail deliveries yet.</td></tr>
                ) : null}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <div className="wm-card">
        <h3>Administrative audit history</h3>
        {!state?.audit?.length ? (
          <p className="canon-muted" style={{ margin: 0 }}>No Welcome Mail audit entries yet.</p>
        ) : (
          <div className="canon-table-wrap">
            <table className="canon-raw-table">
              <thead><tr><th>When</th><th>Actor</th><th>Action</th><th>Target</th><th>Detail</th></tr></thead>
              <tbody>
                {state.audit.map((a, i) => (
                  <tr key={i}>
                    <td>{a.ts_ms ? fmtDateTime(Number(a.ts_ms)) : '—'}</td>
                    <td>{text(a.actor)}</td>
                    <td className="mono">{text(a.action)}</td>
                    <td>{text(a.target)}</td>
                    <td>{text(a.detail)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <p className="canon-muted" style={{ marginTop: 8 }}>
          {state?.database_mode ? (
            <>
              Persistence boundary: database mode stores immutable template revisions in{' '}
              <span className="mono">admin.welcome_template_revisions</span> with the active pointer in{' '}
              <span className="mono">admin.welcome_active</span>; drafts are process-local until activation, test mail writes{' '}
              <span className="mono">admin.mail_*</span>, and automatic delivery/claim state is server-owned.
            </>
          ) : (
            <>
              Persistence boundary: template at <span className="mono">blueprint/welcome_mail.json</span>, server entitlement ledger at{' '}
              <span className="mono">blueprint/welcome_deliveries.json</span>. See the final acceptance report for the Phase III transaction boundary.
            </>
          )}
        </p>
      </div>

      <EntitySelector
        open={selectorOpen}
        onClose={() => setSelectorOpen(false)}
        onSelect={onSelectAttachment}
        onSelectBatch={onSelectAttachmentBatch}
        allowSets
        attachedItemIds={attachments.map((a) => text(a.item_id))}
        title="Add canonical item or character to Welcome Mail"
      />
    </div>
  );
}
