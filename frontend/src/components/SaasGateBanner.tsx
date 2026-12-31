// SPDX-License-Identifier: AGPL-3.0-or-later

import type { SaasErrorBanner } from '../types/chart';

interface SaasGateBannerProps {
  error: SaasErrorBanner;
  retryCountdown?: number;
  onOpenAuth?: (mode: 'login' | 'register') => void;
  onOpenAccount?: () => void;
  onTryFreePreview?: () => void;
}

/**
 * Renders actionable SaaS auth/upgrade/quota banners for HTTP 401/402/403 errors
 * while preserving exact diagnostic error display for 429/503/500/network issues.
 */
export function SaasGateBanner({
  error,
  retryCountdown = 0,
  onOpenAuth,
  onOpenAccount,
  onTryFreePreview,
}: SaasGateBannerProps) {
  const isEmailUnverified = error.code === 'email_not_verified';
  const isAuthRequired =
    error.status === 401 ||
    error.code.includes('auth_required') ||
    error.code.includes('invalid_session');
  const isProRequired = !isEmailUnverified && (error.status === 403 || error.code.includes('pro_required'));
  const isQuotaExceeded = error.status === 402 || error.code.includes('quota_exceeded');

  if (isEmailUnverified) {
    return (
      <div className="alert alert-warning saas-gate-banner" role="alert">
        <div>
          <strong>Email verification required:</strong> {error.message}
        </div>
        {onOpenAccount && (
          <div className="saas-gate-actions no-print">
            <button type="button" className="btn-gold-outline" onClick={onOpenAccount}>
              Enter 6-Digit Code
            </button>
          </div>
        )}
      </div>
    );
  }

  if (isAuthRequired) {
    return (
      <div className="alert alert-warning saas-gate-banner" role="alert">
        <div>
          <strong>Sign in required:</strong> {error.message}
        </div>
        {onOpenAuth && (
          <div className="saas-gate-actions no-print">
            <button
              type="button"
              className="btn-gold-outline"
              onClick={() => onOpenAuth('register')}
            >
              Create Free Account
            </button>
            <button type="button" className="btn-chip" onClick={() => onOpenAuth('login')}>
              Sign In
            </button>
          </div>
        )}
      </div>
    );
  }

  if (isProRequired) {
    return (
      <div className="alert alert-warning saas-gate-banner" role="alert">
        <div>
          <strong>Natalis Pro Feature:</strong> {error.message}
        </div>
        {(onOpenAccount || onTryFreePreview) && (
          <div className="saas-gate-actions no-print">
            {onOpenAccount && (
              <button type="button" className="btn-gold-outline" onClick={onOpenAccount}>
                View Pro Plans ($9.99/mo)
              </button>
            )}
            {onTryFreePreview && (
              <button type="button" className="btn-chip" onClick={onTryFreePreview}>
                Try Free Digest Preview (Sec 1)
              </button>
            )}
          </div>
        )}
      </div>
    );
  }

  if (isQuotaExceeded) {
    return (
      <div className="alert alert-warning saas-gate-banner" role="alert">
        <div>
          <strong>Monthly Quota Reached:</strong> {error.message}
        </div>
        {onOpenAccount && (
          <div className="saas-gate-actions no-print">
            <button type="button" className="btn-gold-outline" onClick={onOpenAccount}>
              View Plans &amp; Usage
            </button>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="alert alert-danger" role="alert">
      <strong>{error.code}:</strong> {error.message}
      {retryCountdown > 0 && <span className="mono"> (Retry in {retryCountdown}s)</span>}
    </div>
  );
}
