// SPDX-License-Identifier: AGPL-3.0-or-later

import { LEGAL_ROUTES, LEGAL_SUPPORT_EMAIL } from '../utils/legalRoutes';

interface PricingPageProps {
  isSignedIn: boolean;
  isPro: boolean;
  onNavigate: (path: string) => void;
  onOpenAuth: (tab: 'login' | 'register') => void;
}

interface PricingTier {
  id: 'free' | 'pro_monthly' | 'pro_yearly' | 'chart_pass';
  name: string;
  price: string;
  badge: string;
  description: string;
  features: string[];
  featured?: boolean;
}

const PRICING_TIERS: readonly PricingTier[] = [
  {
    id: 'free',
    name: 'Free',
    price: '$0',
    badge: 'Forever Free',
    description: 'Precision Swiss Ephemeris charts with a starter monthly AI allowance.',
    features: [
      'Unlimited Swiss Ephemeris DE441 charts (all 6 engines)',
      '1 AI Visual Digest reading / month',
      '2 Chart Q&A questions / month',
      'Up to 2 Cloud Vault saved charts',
      'SVG / PNG / Markdown exports',
    ],
  },
  {
    id: 'pro_monthly',
    name: 'Natalis Pro Monthly',
    price: '$9.99 / mo',
    badge: 'Most Popular',
    description: 'Full automated AI interpretations across every calculation engine.',
    featured: true,
    features: [
      '60 full Deep Dive & Visual Digest AI readings / month (all 6 engines)',
      '200 grounded Chart Q&A messages / month',
      'Unlimited Cloud Vault saved charts',
      'Weekly Peak Transit email alerts (≤ 1.0°)',
      'Printable full reports',
      'Cancel anytime',
    ],
  },
  {
    id: 'pro_yearly',
    name: 'Natalis Pro Yearly',
    price: '$79 / yr',
    badge: 'Save 34%',
    description: 'Everything in Natalis Pro billed annually for long-term chart work.',
    features: [
      'Everything in Natalis Pro Monthly',
      '$6.58 / mo effective billed annually',
      'Instant automated Pro activation',
      'Cancel anytime via billing portal',
    ],
  },
  {
    id: 'chart_pass',
    name: 'One-Time Chart Pass',
    price: '$4.99 once',
    badge: 'No Subscription',
    description: 'On-demand reading credits with zero recurring commitment.',
    features: [
      '3 full Deep Dive AI readings (any engine)',
      '25 grounded Chart Q&A credits',
      'Credits never expire',
      'One-time payment with no recurring billing',
    ],
  },
];

export function PricingPage({
  isSignedIn,
  isPro,
  onNavigate,
  onOpenAuth,
}: PricingPageProps) {
  const getCta = (tierId: PricingTier['id']): { label: string; action: () => void } => {
    switch (tierId) {
      case 'free':
        return isSignedIn
          ? { label: 'Open Calculator', action: () => onNavigate('/') }
          : { label: 'Create Free Account', action: () => onOpenAuth('register') };
      case 'pro_monthly':
        if (isPro) return { label: 'Manage Subscription', action: () => onOpenAuth('login') };
        if (isSignedIn) return { label: 'Upgrade to Monthly', action: () => onOpenAuth('login') };
        return { label: 'Get Pro Monthly', action: () => onOpenAuth('register') };
      case 'pro_yearly':
        if (isPro) return { label: 'Manage Subscription', action: () => onOpenAuth('login') };
        if (isSignedIn) return { label: 'Upgrade to Yearly', action: () => onOpenAuth('login') };
        return { label: 'Get Pro Yearly', action: () => onOpenAuth('register') };
      case 'chart_pass':
        return isSignedIn
          ? { label: 'Buy Chart Pass', action: () => onOpenAuth('login') }
          : { label: 'Get Chart Pass', action: () => onOpenAuth('register') };
    }
  };

  return (
    <article className="card legal-page pricing-page" aria-labelledby="pricing-page-heading">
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
              className="btn-chip legal-tab-link"
              onClick={(e) => {
                e.preventDefault();
                onNavigate(item.path);
              }}
            >
              {item.shortLabel}
            </a>
          ))}
        </div>
      </div>

      <header className="legal-page-title">
        <h2 id="pricing-page-heading">Simple, Transparent Pricing</h2>
        <p className="muted">
          Natalis is a 100% automated digital web SaaS (Swiss Ephemeris DE441 + Cloud AI) with
          instant online access and zero live human consultations. Questions? Email{' '}
          <a href={`mailto:${LEGAL_SUPPORT_EMAIL}`}>{LEGAL_SUPPORT_EMAIL}</a>.
        </p>
      </header>

      <div className="pricing-grid">
        {PRICING_TIERS.map((tier) => {
          const cta = getCta(tier.id);
          return (
            <section
              key={tier.id}
              className={tier.featured ? 'pricing-card pricing-card-featured' : 'pricing-card'}
              aria-label={tier.name}
            >
              <div className="pricing-card-head">
                <span className="billing-plan-name">{tier.name}</span>
                <span className="billing-plan-badge">{tier.badge}</span>
              </div>
              <div className="pricing-price mono">{tier.price}</div>
              <p className="billing-plan-desc">{tier.description}</p>
              <ul className="pricing-features">
                {tier.features.map((feature) => (
                  <li key={feature}>{feature}</li>
                ))}
              </ul>
              <button
                type="button"
                className={
                  tier.featured
                    ? 'btn-gold-solid pricing-cta'
                    : 'btn-gold-outline pricing-cta'
                }
                onClick={cta.action}
              >
                {cta.label}
              </button>
            </section>
          );
        })}
      </div>

      <p className="pricing-footnote">
        Payments, invoicing, and global sales tax/VAT are handled securely by our Merchant of
        Record, <strong>Dodo Payments</strong>. Subscriptions can be managed or canceled anytime from your
        Account &amp; Billing portal. See our{' '}
        <a
          href="/legal/refunds"
          onClick={(e) => {
            e.preventDefault();
            onNavigate('/legal/refunds');
          }}
        >
          Refund Policy
        </a>{' '}
        and{' '}
        <a
          href="/legal/terms"
          onClick={(e) => {
            e.preventDefault();
            onNavigate('/legal/terms');
          }}
        >
          Terms of Service
        </a>
        , or contact{' '}
        <a href={`mailto:${LEGAL_SUPPORT_EMAIL}`}>{LEGAL_SUPPORT_EMAIL}</a>.
      </p>
    </article>
  );
}
