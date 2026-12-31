// SPDX-License-Identifier: AGPL-3.0-or-later

//! Legal & compliance pages served cleanly at HTTP 200 under `/legal/*`.
//! Customize the top constants below before activating live paid checkout.

export const LEGAL_BUSINESS_NAME = 'Natalis';
export const LEGAL_SUPPORT_EMAIL = 'natalis.support@gmail.com';
export const LEGAL_GOVERNING_LAW = 'Republic of the Philippines';
export const LEGAL_LAST_UPDATED = '2026-12-31';

export interface LegalSection {
  heading: string;
  paragraphs: string[];
}

export interface LegalRouteConfig {
  path: string;
  shortLabel: string;
  title: string;
  description: string;
  heading: string;
  sections: LegalSection[];
}

export const LEGAL_ROUTES: readonly LegalRouteConfig[] = [
  {
    path: '/legal/terms',
    shortLabel: 'Terms',
    title: 'Terms of Service — Natalis',
    description:
      'Terms of Service governing use of Natalis birth chart calculations, Cloud Vault storage, and AI interpretation features.',
    heading: 'Terms of Service',
    sections: [
      {
        heading: '1. Acceptance & Age Requirement',
        paragraphs: [
          `By creating an account or using Natalis (operated by ${LEGAL_BUSINESS_NAME}), you confirm that you are at least 18 years old and agree to these Terms of Service, our Privacy Policy, our Refund Policy, and our Astrology & AI Disclaimer.`,
        ],
      },
      {
        heading: '2. Entertainment & Self-Reflection Only',
        paragraphs: [
          'Natalis provides astronomical chart calculations and AI-generated astrological interpretations strictly for entertainment, educational, and self-reflection purposes. Nothing on this website constitutes medical, mental health, legal, financial, or professional advice.',
        ],
      },
      {
        heading: '3. AI-Generated Output Disclaimer',
        paragraphs: [
          'Written readings and chart Q&A responses are generated probabilistically by third-party cloud language models based on computed chart data. AI text may contain inaccuracies, omissions, or interpretive bias and carries no predictive guarantee.',
        ],
      },
      {
        heading: '4. Third-Party Birth Data Permission',
        paragraphs: [
          'When computing Synastry, Composite, or saved charts for another individual, you represent that you have permission to enter and store their birth date, time, and city.',
        ],
      },
      {
        heading: '5. Accounts, Acceptable Use & Termination',
        paragraphs: [
          'You are responsible for keeping your login credentials secure. Automated account creation, scraping, bypassing usage quotas, abusing API endpoints, or unlawful activity may result in immediate account suspension or termination without refund.',
        ],
      },
      {
        heading: '6. Availability ("As-Is")',
        paragraphs: [
          'Natalis is provided on an "as-is" and "as-available" basis without warranties of uninterrupted uptime. Temporary interruptions may occur due to maintenance or third-party outages (cloud hosting, AI providers, email delivery, or payment processors).',
        ],
      },
      {
        heading: '7. Limitation of Liability',
        paragraphs: [
          `To the maximum extent permitted by applicable law, ${LEGAL_BUSINESS_NAME} shall not be liable for any indirect, incidental, special, consequential, or punitive damages, or for personal decisions made based on chart outputs or AI text. Total aggregate liability for any claim arising out of or relating to Natalis is capped at the total amount you paid to Natalis in the 12 months preceding the claim, or $50 USD, whichever is less.`,
        ],
      },
      {
        heading: '8. Governing Law & Informal Resolution',
        paragraphs: [
          `These Terms are governed by the laws of the ${LEGAL_GOVERNING_LAW}, without regard to conflict-of-law principles. Before initiating any formal dispute, you agree to email ${LEGAL_SUPPORT_EMAIL} and allow 30 days for good-faith informal resolution.`,
        ],
      },
    ],
  },
  {
    path: '/legal/privacy',
    shortLabel: 'Privacy',
    title: 'Privacy Policy — Natalis',
    description:
      'Privacy Policy detailing what data Natalis collects, third-party sub-processors, cookie/local storage use, and account deletion rights.',
    heading: 'Privacy Policy',
    sections: [
      {
        heading: '1. Data We Collect',
        paragraphs: [
          'When you create an account, we store your email address, an Argon2id-hashed password, optional display name, account tier, monthly usage counters, consent timestamp (terms_accepted_at), and any charts you explicitly save to your Cloud Vault.',
          'Guest charts stay strictly inside your browser (IndexedDB). Ask-About-This-Chart Q&A threads live in browser/RAM memory only and are not stored in our database. Server request logs omit raw personal birth dates, times, and coordinates.',
          'IP addresses are processed transiently for rate limiting and Cloudflare Turnstile bot verification.',
        ],
      },
      {
        heading: '2. Third-Party Sub-Processors',
        paragraphs: [
          'OpenRouter (and upstream model providers such as DeepSeek and Anthropic): processes computed astronomical chart JSON and user Q&A prompts to stream AI readings.',
          'Dodo Payments: operates as our Merchant of Record for payments, invoicing, and global sales tax/VAT remittance. Natalis never sees or stores payment card numbers.',
          'Cloudflare: provides DNS, HTTPS edge proxy, DDoS protection, and Turnstile human verification on free signups.',
          'Resend: delivers Weekly Peak Transit email digests to Pro subscribers who explicitly opt in. Every email includes a 1-click unsubscribe link.',
          'Cloud Hosting Provider (e.g., Hetzner, Fly.io, or Railway): hosts the Natalis application server and encrypted PostgreSQL database.',
        ],
      },
      {
        heading: '3. Strictly Necessary Cookies & Local Storage',
        paragraphs: [
          'Natalis uses strictly necessary storage only: the HttpOnly natalis_session authentication cookie, Cloudflare Turnstile security token on signup, and browser IndexedDB for guest saved charts. We use zero advertising pixels or cross-site tracking cookies.',
        ],
      },
      {
        heading: '4. Your Rights & Self-Service Deletion (GDPR, CCPA, RA 10173)',
        paragraphs: [
          `Under applicable privacy laws (including the EU GDPR, California CCPA/CPRA, and the Philippines Data Privacy Act / RA 10173), you may access, export, correct, or permanently delete your personal data. You can permanently delete your account and all Cloud Vault charts instantly inside Account & Billing → Delete Account, or contact ${LEGAL_SUPPORT_EMAIL}.`,
        ],
      },
      {
        heading: '5. Minimum Age',
        paragraphs: [
          'Natalis accounts are restricted to individuals aged 18 or older. We do not knowingly collect personal information from minors.',
        ],
      },
    ],
  },
  {
    path: '/legal/refunds',
    shortLabel: 'Refunds',
    title: 'Refund, Billing & Cancellation Policy — Natalis',
    description:
      'Billing, auto-renewal cancellation, Merchant of Record disclosure, and refund rules for Natalis Pro and One-Time Chart Pass.',
    heading: 'Refund, Billing & Cancellation Policy',
    sections: [
      {
        heading: '1. Merchant of Record',
        paragraphs: [
          'All paid orders on Natalis are processed by Dodo Payments as our Merchant of Record. Dodo Payments handles payment processing, receipts, invoices, and applicable VAT/sales taxes worldwide.',
        ],
      },
      {
        heading: '2. Subscriptions & Cancellation',
        paragraphs: [
          'Natalis Pro Monthly ($9.99/mo) and Pro Yearly ($79/yr) renew automatically until canceled. You may cancel anytime via Account & Billing → Manage Billing & Invoices. After cancellation, you retain Pro access until the end of your current paid billing period.',
        ],
      },
      {
        heading: '3. Refund Eligibility',
        paragraphs: [
          `If you experience a billing error, duplicate charge, or unresolvable technical outage within 14 days of purchase, email ${LEGAL_SUPPORT_EMAIL} with your order receipt for a prompt review and refund via Dodo Payments.`,
          'One-Time Chart Pass credits ($4.99) grant immediate digital AI compute. Once AI reading or Q&A credits have been consumed, those consumed credits are non-refundable except where required by mandatory local consumer protection laws.',
        ],
      },
      {
        heading: '4. Disputes & Chargebacks',
        paragraphs: [
          `Please reach out to ${LEGAL_SUPPORT_EMAIL} before opening a bank or card chargeback. We respond within 2 business days and resolve valid refund requests directly through Dodo Payments.`,
        ],
      },
    ],
  },
  {
    path: '/legal/disclaimer',
    shortLabel: 'Disclaimer',
    title: 'Astrology & AI Disclaimer — Natalis',
    description:
      'Important disclaimer explaining that Natalis astrology charts and AI readings are for entertainment and self-reflection only.',
    heading: 'Astrology & AI Disclaimer',
    sections: [
      {
        heading: '1. Not Professional Advice',
        paragraphs: [
          'Natalis uses precise astronomical math (Swiss Ephemeris DE441) to compute planetary longitudes, houses, and geometric aspects. However, astrological interpretations and AI-generated prose are offered strictly for entertainment, creative reflection, and personal curiosity.',
          'Never rely on Natalis to make medical, psychological, legal, relationship safety, or financial decisions. Always consult a qualified, licensed doctor, therapist, attorney, or financial advisor for serious life matters.',
        ],
      },
      {
        heading: '2. Direct & Unfiltered Tone',
        paragraphs: [
          'AI readings on Natalis may explore challenging psychological themes, relationship friction, or traditional astrological concepts candidly. If you are experiencing distress or a mental health crisis, please reach out to local emergency services or a qualified mental health professional.',
        ],
      },
      {
        heading: '3. Open-Source Attribution',
        paragraphs: [
          'Astronomical calculations use Swiss Ephemeris via swisseph-rs under AGPL-3.0-or-later, with corresponding backend source linked in the site footer. Offline geographic city search uses GeoNames data under CC-BY 4.0.',
        ],
      },
    ],
  },
];

export function matchLegalRoute(pathname: string): LegalRouteConfig | null {
  const clean = pathname.replace(/\/+$/, '') || '/';
  return LEGAL_ROUTES.find((r) => r.path === clean) ?? null;
}

export function applyLegalDocumentMeta(route: LegalRouteConfig): void {
  if (typeof document === 'undefined') return;
  document.title = route.title;
  let meta = document.querySelector('meta[name="description"]');
  if (!meta) {
    meta = document.createElement('meta');
    meta.setAttribute('name', 'description');
    document.head.appendChild(meta);
  }
  meta.setAttribute('content', route.description);
}
