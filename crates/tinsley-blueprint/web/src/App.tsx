import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { UNAUTHORIZED_EVENT, api, setCsrfToken } from './api';
import { DevModeModal } from './components/DevModeModal';
import { Shell } from './components/Shell';
import { BrandLogo } from './components/Brand';
import { Spinner } from './components/ui';
import { ToastProvider, useToast } from './components/Toast';
import { normalizeAuthStatus, normalizeCapabilitiesResponse } from './normalize';
import { LoginPage } from './pages/Login';
import { SessionContext } from './session';
import type { SessionValue } from './session';
import { FALLBACK_ENVIRONMENT } from './types';
import type { AuthStatus, CapabilitiesMeta, CapabilitiesResponse, Feature, LoginResponse, MeResponse, User } from './types';

export default function App() {
  return (
    <ToastProvider>
      <AppRoot />
    </ToastProvider>
  );
}

function BootScreen() {
  return (
    <div className="boot-screen" role="status" aria-live="polite">
      <div className="boot-brand">
        <BrandLogo size={58} />
      </div>
      <div className="boot-status">
        <Spinner label="Opening the control plane" />
        <span>Opening the control plane…</span>
      </div>
    </div>
  );
}

function AppRoot() {
  const toast = useToast();
  const [booting, setBooting] = useState(true);
  const [authStatus, setAuthStatus] = useState<AuthStatus | null>(null);
  const [user, setUser] = useState<User | null>(null);
  const [features, setFeatures] = useState<Feature[]>([]);
  const [capabilityMeta, setCapabilityMeta] = useState<CapabilitiesMeta>({});
  const [capabilitiesLoaded, setCapabilitiesLoaded] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [devModal, setDevModal] = useState<boolean | null>(null);
  const [logoutPending, setLogoutPending] = useState(false);
  const userRef = useRef<User | null>(null);
  userRef.current = user;

  const loadCapabilities = useCallback(async () => {
    try {
      const raw = await api<CapabilitiesResponse>('/api/capabilities');
      const normalized = normalizeCapabilitiesResponse(raw);
      setFeatures(normalized.features);
      const { features: _features, ...meta } = normalized;
      setCapabilityMeta(meta);
    } catch {
      /* keep previous capability list; pages fail closed only on explicit statuses */
    } finally {
      setCapabilitiesLoaded(true);
    }
  }, []);

  // Boot: read public status, then try the session.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const status = await api<AuthStatus>('/api/auth/status');
        if (!cancelled) setAuthStatus(normalizeAuthStatus(status));
      } catch {
        /* status is advisory; /api/auth/me decides whether a session exists */
      }
      try {
        const me = await api<MeResponse>('/api/auth/me');
        if (cancelled) return;
        setCsrfToken(me.csrf_token);
        setUser(me.user);
      } catch {
        if (!cancelled) setUser(null);
      }
      if (!cancelled) setBooting(false);
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  // Capabilities follow the signed-in identity.
  useEffect(() => {
    if (user) {
      void loadCapabilities();
    } else {
      setFeatures([]);
      setCapabilitiesLoaded(false);
    }
  }, [user ? user.username : null, loadCapabilities]); // eslint-disable-line react-hooks/exhaustive-deps

  // Any 401 from a non-auth endpoint drops back to the login screen.
  useEffect(() => {
    const onUnauthorized = () => {
      setCsrfToken(null);
      if (userRef.current) {
        setNotice('Your session has expired or was revoked. Sign in again to continue.');
      }
      setUser(null);
      setFeatures([]);
      setCapabilityMeta({});
      setCapabilitiesLoaded(false);
      setDevModal(null);
      setLogoutPending(false);
    };
    window.addEventListener(UNAUTHORIZED_EVENT, onUnauthorized);
    return () => window.removeEventListener(UNAUTHORIZED_EVENT, onUnauthorized);
  }, []);

  const handleLogin = useCallback(async (username: string, password: string): Promise<void> => {
    const res = await api<LoginResponse>('/api/auth/login', { method: 'POST', body: { username, password } });
    setCsrfToken(res.csrf_token);
    setNotice(null);
    setUser(res.user);
    if (window.location.hash !== '#/overview') {
      window.location.hash = '#/overview';
    }
  }, []);

  const handleLogout = useCallback(async () => {
    setLogoutPending(true);
    try {
      await api('/api/auth/logout', { method: 'POST' });
    } catch {
      /* the local session is cleared regardless of the server response */
    }
    setCsrfToken(null);
    setUser(null);
    setFeatures([]);
    setCapabilityMeta({});
    setCapabilitiesLoaded(false);
    setNotice(null);
    setDevModal(null);
    setLogoutPending(false);
  }, []);

  const sessionValue = useMemo<SessionValue | null>(() => {
    if (!user) return null;
    return {
      user,
      environment: authStatus?.environment ?? FALLBACK_ENVIRONMENT,
      features,
      capabilitiesLoaded,
      capabilityMeta,
      reloadCapabilities: () => {
        void loadCapabilities();
      },
      openDevMode: (enable: boolean) => setDevModal(enable),
      logout: () => {
        void handleLogout();
      },
      logoutPending,
    };
  }, [user, authStatus, features, capabilitiesLoaded, capabilityMeta, loadCapabilities, handleLogout, logoutPending]);

  if (booting) return <BootScreen />;

  if (!sessionValue) {
    return <LoginPage authStatus={authStatus} notice={notice} onLogin={handleLogin} />;
  }

  return (
    <SessionContext.Provider value={sessionValue}>
      <Shell />
      {devModal !== null ? (
        <DevModeModal
          enable={devModal}
          onClose={() => setDevModal(null)}
          onDone={(developerMode) => {
            setUser((u) => (u ? { ...u, developer_mode: developerMode } : u));
            setDevModal(null);
            toast.push(
              developerMode ? 'Elevated actions are now unlocked for this session.' : 'Elevated actions are locked again.',
              developerMode ? 'warn' : 'info',
              developerMode ? 'Developer Mode enabled' : 'Developer Mode disabled',
            );
          }}
        />
      ) : null}
    </SessionContext.Provider>
  );
}
