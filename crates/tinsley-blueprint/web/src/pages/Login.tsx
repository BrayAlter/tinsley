import { useRef, useState } from 'react';
import type { FormEvent } from 'react';
import { ApiError, toApiError } from '../api';
import { BrandMark } from '../components/Sidebar';
import { Icon } from '../components/Icons';
import { EnvironmentBadge, Field, InlineAlert } from '../components/ui';
import { normalizeEnvironment } from '../normalize';
import type { AuthStatus } from '../types';

const PRODUCT = 'BLUEPRINT';
const TAGLINE = 'Engineer your own world.';

const MODULES = [
  ['Players & Saves', 'Progression, roster, wallet, inventory and mail claims from real saves'],
  ['Game Catalog', 'Authored item data with local asset enrichment and provenance'],
  ['Sparrow Post', 'In-game mail delivery with live preview and claim tracking'],
  ['Quest Inspector', 'Condition status, blockers and dependencies per account'],
  ['Rewards & Economy', 'Versioned reward policy with deterministic preview'],
  ['Operations', 'Clockwork logs, Archive checkpoints, Foundry diagnostics and service control'],
];

export function LoginPage({
  authStatus,
  notice,
  onLogin,
}: {
  authStatus: AuthStatus | null;
  notice: string | null;
  onLogin: (username: string, password: string) => Promise<void>;
}) {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [rateLimited, setRateLimited] = useState(false);
  const passwordRef = useRef<HTMLInputElement>(null);

  const product = authStatus?.product || PRODUCT;
  const tagline = authStatus?.tagline || TAGLINE;
  const initialized = authStatus ? authStatus.initialized : null;
  const environment = normalizeEnvironment(authStatus?.environment);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    const u = username.trim();
    if (!u || !password) {
      setError('Enter both your username and password.');
      setRateLimited(false);
      return;
    }
    setBusy(true);
    setError(null);
    setRateLimited(false);
    try {
      await onLogin(u, password);
    } catch (err) {
      const apiErr = err instanceof ApiError ? err : toApiError(err);
      setRateLimited(apiErr.status === 429);
      setError(apiErr.message);
      setBusy(false);
      passwordRef.current?.focus();
    }
  };

  return (
    <div className="login-page">
      <section className="login-hero" aria-label={`${product} — ${tagline}`}>
        <div className="login-hero-top">
          <div className="login-brand">
            <BrandMark size={44} />
            <div>
              <div className="login-brand-name">{product}</div>
              <div className="login-brand-sub">Tinsley Administration Suite</div>
            </div>
          </div>
          <div className="login-hero-env">
            <EnvironmentBadge environment={environment} />
            {environment.description ? <p className="login-env-desc">{environment.description}</p> : null}
          </div>
        </div>

        <div className="login-hero-mid">
          <h1 className="login-headline">
            Engineer your <em>own world.</em>
          </h1>
          <p className="login-lede">
            One control plane for the Tinsley private server — players and saves, the item catalog, Sparrow Post deliveries, reward policy, quest diagnostics
            and the services that keep it running.
          </p>
          <ul className="login-modules">
            {MODULES.map(([title, text]) => (
              <li key={title}>
                <span className="login-module-mark" aria-hidden="true" />
                <span>
                  <strong>{title}</strong>
                  <span className="login-module-text">{text}</span>
                </span>
              </li>
            ))}
          </ul>
        </div>

        <div className="login-hero-foot">
          <span>Local control plane</span>
          <span className="dot-sep" aria-hidden="true">
            ·
          </span>
          <span>No external assets</span>
          <span className="dot-sep" aria-hidden="true">
            ·
          </span>
          <span>Every action audited</span>
        </div>
      </section>

      <section className="login-side" aria-label="Sign in">
        <div className="login-panel">
          <div className="login-panel-head">
            <h2 className="login-title">Sign in</h2>
            <p className="login-sub">Use your Blueprint administrator credentials.</p>
          </div>

          {notice ? (
            <InlineAlert tone="warn" title="Session ended">
              {notice}
            </InlineAlert>
          ) : null}

          <form className="form-stack" onSubmit={submit} noValidate>
            <Field label="Username" htmlFor="login-username">
              <input
                id="login-username"
                className="input input-lg"
                type="text"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                autoComplete="username"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                placeholder="Your username"
                autoFocus
                disabled={busy}
                aria-invalid={error && !username.trim() ? true : undefined}
              />
            </Field>

            <Field label="Password" htmlFor="login-password">
              <div className="input-affix">
                <input
                  ref={passwordRef}
                  id="login-password"
                  className="input input-lg"
                  type={showPassword ? 'text' : 'password'}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  autoComplete="current-password"
                  placeholder="Your password"
                  disabled={busy}
                />
                <button
                  type="button"
                  className="icon-btn input-affix-btn"
                  onClick={() => setShowPassword((s) => !s)}
                  aria-label={showPassword ? 'Hide password' : 'Show password'}
                  title={showPassword ? 'Hide password' : 'Show password'}
                >
                  <Icon name={showPassword ? 'eyeOff' : 'eye'} size={17} />
                </button>
              </div>
            </Field>

            {error ? (
              <div className="alert alert-danger" role="alert">
                <span className="alert-icon">
                  <Icon name="alertCircle" size={18} />
                </span>
                <div className="alert-body">
                  <div className="alert-title">{rateLimited ? 'Too many failed attempts' : 'Sign-in failed'}</div>
                  <div className="alert-text">{error}</div>
                  {rateLimited ? (
                    <div className="alert-meta">Sign-in is rate limited per IP after 5 failures. Wait 60 seconds before trying again.</div>
                  ) : null}
                </div>
              </div>
            ) : null}

            <button type="submit" className="btn btn-primary btn-lg btn-block" disabled={busy}>
              {busy ? <span className="spinner spinner-inline" aria-hidden="true" /> : <Icon name="key" size={16} />}
              {busy ? 'Signing in…' : 'Sign in'}
            </button>
          </form>

          <div className="login-secure">
            <Icon name="shield" size={15} />
            <span>
              Sessions live in an HttpOnly cookie and every change is CSRF-protected. Using a bootstrap or temporary password? Change it in Settings &amp;
              Admins as soon as you sign in.
            </span>
          </div>

          {initialized === false ? (
            <div className="login-note login-note-first">
              <span className="login-note-icon" aria-hidden="true">
                <Icon name="alertTriangle" size={16} />
              </span>
              <div>
                <strong>First run — no administrators exist yet.</strong> The backend created the <code className="mono">owner</code> account and wrote its
                generated password to <code className="mono">bootstrap-owner-password.txt</code> in the Blueprint data directory. Sign in with it, then change
                the password in Settings &amp; Admins.
              </div>
            </div>
          ) : (
            <details className="disclosure login-help">
              <summary>
                <Icon name="help" size={14} />
                First run or locked out?
              </summary>
              <div className="login-help-body">
                Sign in as <code className="mono">owner</code> with the password the backend wrote to{' '}
                <code className="mono">&lt;blueprint_data&gt;/bootstrap-owner-password.txt</code>, then change it in Settings &amp; Admins. Lost access is
                recovered on the host by resetting that file or the <code className="mono">TINSLEY_BLUEPRINT_OWNER_PASSWORD</code> override.
              </div>
            </details>
          )}

          {authStatus === null ? (
            <p className="login-service-note">
              <Icon name="alertTriangle" size={14} /> Could not read <code className="mono">/api/auth/status</code>. If the backend is still starting, sign-in
              will report when it is reachable.
            </p>
          ) : (
            <p className="login-service-note">
              <Icon name="shield" size={14} /> {product} · {tagline}
            </p>
          )}
        </div>
      </section>
    </div>
  );
}
