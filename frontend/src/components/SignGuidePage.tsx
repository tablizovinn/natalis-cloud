// SPDX-License-Identifier: AGPL-3.0-or-later

//! Dedicated SEO Zodiac Sign Guide page for all 36 `/sun-sign/*`, `/moon-sign/*`,
//! and `/rising-sign/*` routes.

import { BIG_THREE_BY_SIGN } from '../utils/bigThreeCopy';
import {
  ZODIAC_SIGN_SLUGS,
  type SignGuideRole,
  type SignGuideRoute,
} from '../utils/signGuides';

interface SignGuidePageProps {
  route: SignGuideRoute;
  onNavigate: (path: string) => void;
}

const ROLE_LABELS: Readonly<Record<SignGuideRole, string>> = {
  sun: 'Sun',
  moon: 'Moon',
  rising: 'Rising',
};

const ROLE_CONTEXT: Readonly<Record<SignGuideRole, string>> = {
  sun: 'Your Sun sign describes core identity, vitality, conscious direction, and the qualities you grow into across life. Read alongside your house placement and aspects, it reveals where you aim to shine and build lasting meaning.',
  moon: 'Your Moon sign governs instinctive emotions, stress recovery, comfort routines, and unspoken inner needs. Even when your Sun sign faces outward, your Moon sign explains how you process closeness and feel truly at home.',
  rising:
    'Your Rising sign (Ascendant) marks the zodiac sign crossing the eastern horizon at the exact minute you were born. It shapes first impressions, instinctive style in new situations, and determines the entire layout of your 12 astrological houses.',
};

export function SignGuidePage({ route, onNavigate }: SignGuidePageProps) {
  const { copy, details, role, sign } = route;
  const roleLabel = ROLE_LABELS[role];
  const oppositeCopy = BIG_THREE_BY_SIGN[details.opposite];

  return (
    <article className="card legal-page sign-guide-page" aria-labelledby="sign-guide-heading">
      <div className="legal-page-head no-print">
        <button type="button" className="btn-chip" onClick={() => onNavigate('/')}>
          &larr; Back to Calculator
        </button>
        <div className="legal-nav-tabs" role="tablist" aria-label="Placement role">
          {(['sun', 'moon', 'rising'] as const).map((r) => {
            const targetPath = `/${r}-sign/${sign}`;
            return (
              <a
                key={r}
                href={targetPath}
                role="tab"
                aria-selected={r === role}
                className={r === role ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={(e) => {
                  e.preventDefault();
                  onNavigate(targetPath);
                }}
              >
                {copy.label} {ROLE_LABELS[r]}
              </a>
            );
          })}
        </div>
      </div>

      <header className="sign-guide-hero">
        <div className="sign-guide-hero-main">
          <span className="sign-guide-glyph" aria-hidden="true">
            {copy.glyph}
          </span>
          <div>
            <span className="welcome-hero-eyebrow">
              {copy.element} &middot; {copy.modality} &middot; Ruler: {details.ruler}
            </span>
            <h1 id="sign-guide-heading">{route.heading}</h1>
            <p className="muted sign-guide-archetype">
              <strong>{copy.archetype}</strong> &mdash; Opposite Sign:{' '}
              {oppositeCopy.glyph} {oppositeCopy.label}
            </p>
            <div className="welcome-hero-pills">
              {details.keywords.map((kw) => (
                <span key={kw} className="hero-pill">
                  {kw}
                </span>
              ))}
            </div>
          </div>
        </div>
        <div className="welcome-hero-actions">
          <button
            type="button"
            className="btn-gold-solid"
            onClick={() => onNavigate(route.calculatorPath)}
          >
            Calculate Your Exact Chart Free &rarr;
          </button>
          <button
            type="button"
            className="btn-gold-outline"
            onClick={() => onNavigate('/big-three-calculator')}
          >
            Big Three Calculator
          </button>
        </div>
      </header>

      <div className="sign-guide-grid">
        <section className="sign-guide-card">
          <h2>Core Meaning &amp; Personality</h2>
          <p>{copy[role]}</p>
          <p className="muted">{ROLE_CONTEXT[role]}</p>
        </section>

        <section className="sign-guide-card">
          <h2>Strengths &amp; Growth Edge</h2>
          <p>
            <strong>Key Strengths:</strong> {details.strengths}
          </p>
          <p>
            <strong>Growth Edge:</strong> {details.growthEdge}
          </p>
          <p className="muted">
            <strong>Compatibility Vibe:</strong> {details.compatibilityNote}
          </p>
        </section>

        <section className="sign-guide-card sign-guide-card-wide">
          <h2>Tropical vs. Sidereal &amp; House Context</h2>
          <p>
            In Western Tropical astrology, {copy.label} {roleLabel} is anchored to the seasonal
            equinoxes. In Sidereal (Lahiri ayanamsa) astrology, the zodiac shifts roughly 24&deg;
            backward to track the observable constellations &mdash; meaning many people discover a
            different sign when comparing both systems. On NatalisChart you can toggle{' '}
            <strong>Tropical &harr; Sidereal</strong> and switch across{' '}
            <strong>5 house systems</strong> (Placidus, Whole Sign, Equal, Koch, Porphyry) for free.
          </p>
        </section>
      </div>

      <section className="showcase-block sign-guide-faq" aria-labelledby="sign-guide-faq-heading">
        <div className="showcase-head">
          <span className="welcome-hero-eyebrow">FAQ</span>
          <h2 id="sign-guide-faq-heading">
            {copy.label} {roleLabel} &mdash; Frequently Asked Questions
          </h2>
        </div>
        <div className="faq-list">
          {route.faqs.map((item) => (
            <details key={item.q} className="faq-item">
              <summary>{item.q}</summary>
              <p>{item.a}</p>
            </details>
          ))}
        </div>
      </section>

      <section className="showcase-block" aria-labelledby="sign-guide-all-heading">
        <div className="showcase-head">
          <span className="welcome-hero-eyebrow">Zodiac Guide Index</span>
          <h2 id="sign-guide-all-heading">Explore All 12 {roleLabel} Signs</h2>
        </div>
        <div className="sign-guide-links-grid">
          {ZODIAC_SIGN_SLUGS.map((slug) => {
            const c = BIG_THREE_BY_SIGN[slug];
            const href = `/${role}-sign/${slug}`;
            return (
              <a
                key={slug}
                href={href}
                className={slug === sign ? 'btn-chip btn-chip-active' : 'btn-chip'}
                onClick={(e) => {
                  e.preventDefault();
                  onNavigate(href);
                }}
              >
                {c.glyph} {c.label} {roleLabel}
              </a>
            );
          })}
        </div>
      </section>

      <section className="showcase-cta-strip">
        <div>
          <h3>Want Your Full Natal Chart Report &amp; Shareable Big Three Card?</h3>
          <p className="muted">
            Calculate your exact degrees free with Swiss Ephemeris DE441 precision, download Story
            (9:16) or Square (1:1) cards, or unlock printable AI PDF reports starting at $4.99.
          </p>
        </div>
        <div className="welcome-hero-actions">
          <button
            type="button"
            className="btn-gold-solid"
            onClick={() => onNavigate('/natal-chart-report')}
          >
            Free Natal Chart Report &rarr;
          </button>
          <button
            type="button"
            className="btn-gold-outline"
            onClick={() => onNavigate('/pricing')}
          >
            Compare Plans
          </button>
        </div>
      </section>
    </article>
  );
}
