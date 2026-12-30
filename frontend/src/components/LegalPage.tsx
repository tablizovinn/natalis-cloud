// SPDX-License-Identifier: AGPL-3.0-or-later

import {
  LEGAL_BUSINESS_NAME,
  LEGAL_LAST_UPDATED,
  LEGAL_ROUTES,
  LEGAL_SUPPORT_EMAIL,
  type LegalRouteConfig,
} from '../utils/legalRoutes';

interface LegalPageProps {
  route: LegalRouteConfig;
  onNavigate: (path: string) => void;
}

export function LegalPage({ route, onNavigate }: LegalPageProps) {
  return (
    <article className="card legal-page" aria-labelledby="legal-page-heading">
      <div className="legal-page-head no-print">
        <button
          type="button"
          className="btn-chip"
          onClick={() => onNavigate('/')}
        >
          &larr; Back to Calculator
        </button>
        <div className="legal-nav-tabs" role="navigation" aria-label="Legal documents">
          {LEGAL_ROUTES.map((item) => (
            <a
              key={item.path}
              href={item.path}
              className={
                item.path === route.path
                  ? 'btn-chip btn-chip-active legal-tab-link'
                  : 'btn-chip legal-tab-link'
              }
              onClick={(e) => {
                e.preventDefault();
                onNavigate(item.path);
              }}
            >
              {item.shortLabel}
            </a>
          ))}
        </div>
        <button
          type="button"
          className="btn-chip"
          onClick={() => window.print()}
        >
          Print
        </button>
      </div>

      <header className="legal-page-title">
        <h2 id="legal-page-heading">{route.heading}</h2>
        <p className="muted mono">
          Last updated: {LEGAL_LAST_UPDATED} &middot; Operator: {LEGAL_BUSINESS_NAME} &middot;{' '}
          <a href={`mailto:${LEGAL_SUPPORT_EMAIL}`}>{LEGAL_SUPPORT_EMAIL}</a>
        </p>
      </header>

      <div className="legal-page-body">
        {route.sections.map((section) => (
          <section key={section.heading} className="legal-section">
            <h3>{section.heading}</h3>
            {section.paragraphs.map((p, idx) => (
              <p key={idx}>{p}</p>
            ))}
          </section>
        ))}
      </div>
    </article>
  );
}
