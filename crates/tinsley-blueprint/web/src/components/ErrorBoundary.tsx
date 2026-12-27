import { Component } from 'react';
import type { ErrorInfo, ReactNode } from 'react';
import { Icon } from './Icons';

interface Props {
  children: ReactNode;
  resetKey: string;
}

interface State {
  error: Error | null;
}

/** Catches render-time crashes in a page so the shell (navigation) survives. */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    // Intentionally console-only: no telemetry, no external calls.
    console.error('BLUEPRINT view error', error, info.componentStack);
  }

  componentDidUpdate(prevProps: Props): void {
    if (prevProps.resetKey !== this.props.resetKey && this.state.error) {
      this.setState({ error: null });
    }
  }

  render(): ReactNode {
    if (this.state.error) {
      return (
        <div className="card crash-card" role="alert">
          <div className="eyebrow">View error</div>
          <h2 className="crash-title">This view could not be rendered</h2>
          <p className="crash-text">
            The rest of the suite is still available. The unexpected response or data shape is shown below so it can be reported.
          </p>
          <pre className="json-block crash-pre">{String(this.state.error?.message || this.state.error)}</pre>
          <div className="crash-actions">
            <button type="button" className="btn btn-primary" onClick={() => this.setState({ error: null })}>
              <Icon name="refresh" size={15} />
              Try again
            </button>
            <button type="button" className="btn" onClick={() => window.location.reload()}>
              Reload suite
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
