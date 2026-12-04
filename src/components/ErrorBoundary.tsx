import { Component, type ErrorInfo, type ReactNode } from 'react';
import { t } from '@/lib/i18n';
import { Icon } from '@/lib/icons';

interface ErrorBoundaryProps {
  /** Bei Wechsel (z. B. Route-Wechsel) wird ein vorheriger Fehlerzustand automatisch zurückgesetzt. */
  resetKey?: string;
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  override state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  override componentDidUpdate(prevProps: ErrorBoundaryProps): void {
    if (this.state.error && prevProps.resetKey !== this.props.resetKey) {
      this.setState({ error: null });
    }
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error('[Quorum] UI error boundary caught:', error, info.componentStack);
  }

  private handleReset = () => {
    this.setState({ error: null });
  };

  override render(): ReactNode {
    const { error } = this.state;
    if (!error) {
      return this.props.children;
    }
    return (
      <div className="grid h-full place-items-center p-6">
        <div className="w-full max-w-md space-y-3 rounded-lumen-lg border border-bad/30 bg-surface p-5 shadow-lg">
          <div className="flex items-center gap-2.5 text-bad">
            <Icon name="lucide:triangle-alert" size={18} />
            <h2 className="text-[14px] font-semibold">{t('Ansicht konnte nicht dargestellt werden')}</h2>
          </div>
          <p className="text-[12.5px] text-muted">
            {t('Ein unerwarteter Fehler ist aufgetreten. Deine Chats und Einstellungen bleiben erhalten.')}
          </p>
          <pre className="max-h-32 overflow-auto rounded-lumen-sm border border-edge bg-bg/70 p-2.5 font-mono text-[11px] text-subtle">
            {error.message || String(error)}
          </pre>
          <div className="flex flex-wrap gap-2 pt-1">
            <button type="button" className="btn btn-primary" onClick={this.handleReset}>
              <Icon name="lucide:rotate-ccw" size={13} />
              {t('Erneut versuchen')}
            </button>
            <button type="button" className="btn" onClick={() => window.location.reload()}>
              <Icon name="lucide:refresh-cw" size={13} />
              {t('Oberfläche neu laden')}
            </button>
          </div>
        </div>
      </div>
    );
  }
}
