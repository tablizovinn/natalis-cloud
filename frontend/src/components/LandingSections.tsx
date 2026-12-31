// SPDX-License-Identifier: AGPL-3.0-or-later

//! Compact homepage introduction, instant Big Three plain-English summary,
//! 6-engine services showcase, How It Works, and FAQ accordion (all `.no-print`).

import type { AskEngine, NatalChart } from '../types/chart';
import { BIG_THREE_BY_SIGN, extractBigThree } from '../utils/bigThreeCopy';
import type { SeoRouteConfig } from '../utils/seoRoutes';
import { ZODIAC_SIGN_SLUGS } from '../utils/signGuides';

interface WelcomeHeroStripProps {
  onFocusBirthForm: () => void;
  onNavigatePricing: () => void;
}

export function WelcomeHeroStrip({
  onFocusBirthForm,
  onNavigatePricing,
}: WelcomeHeroStripProps) {
  return (
    <section
      className="card welcome-hero no-print"
      aria-labelledby="welcome-hero-heading"
    >
      <div className="welcome-hero-copy">
        <span className="welcome-hero-eyebrow">NatalisChart · Swiss Ephemeris DE441</span>
        <h2 id="welcome-hero-heading">
          Precision Birth Chart Calculator &amp; AI Astrology Interpreter
        </h2>
        <p className="muted">
          Sub-arcsecond astronomical math across Tropical &amp; Sidereal (Lahiri) zodiacs, 5 house
          systems, and 6 interactive astrology engines — free to calculate, with grounded AI
          readings and printable full PDF reports.
        </p>
        <div className="welcome-hero-pills" aria-label="Platform highlights">
          <span className="hero-pill">Swiss Ephemeris DE441</span>
          <span className="hero-pill">Tropical &amp; Sidereal</span>
          <span className="hero-pill">5 House Systems</span>
          <span className="hero-pill">6 Engines</span>
          <span className="hero-pill">Printable PDFs</span>
          <span className="hero-pill">No Signup Needed</span>
        </div>
      </div>

      <div className="welcome-hero-actions">
        <button
          type="button"
          className="btn-gold-solid"
          onClick={onFocusBirthForm}
        >
          Calculate Your Chart &darr;
        </button>
        <button
          type="button"
          className="btn-gold-outline"
          onClick={onNavigatePricing}
        >
          View Pricing (From $4.99)
        </button>
      </div>
    </section>
  );
}

interface BigThreeCardProps {
  chart: NatalChart;
  highlightRole?: 'rising' | 'moon' | 'big_three';
  onOpenAiReading: () => void;
  onDownloadBigThreeCard: (format: 'story' | 'square') => void;
}

export function BigThreeCard({
  chart,
  highlightRole,
  onOpenAiReading,
  onDownloadBigThreeCard,
}: BigThreeCardProps) {
  const { sun, moon, rising } = extractBigThree(chart);
  if (!sun && !moon && !rising) return null;

  const items = [sun, moon].filter((x): x is NonNullable<typeof x> => x !== null);
  const isRisingHighlighted = highlightRole === 'big_three' || highlightRole === 'rising';

  return (
    <section
      className="card big-three-section no-print"
      aria-labelledby="big-three-heading"
    >
      <div className="big-three-head">
        <div>
          <span className="welcome-hero-eyebrow">Instant Beginner Summary · Free</span>
          <h3 id="big-three-heading">Your Big Three at a Glance</h3>
        </div>
        <div className="big-three-actions">
          <button
            type="button"
            className="btn-chip"
            onClick={() => onDownloadBigThreeCard('story')}
          >
            Story Card (9:16)
          </button>
          <button
            type="button"
            className="btn-chip"
            onClick={() => onDownloadBigThreeCard('square')}
          >
            Square Card (1:1)
          </button>
          <button
            type="button"
            className="btn-gold-outline"
            onClick={onOpenAiReading}
          >
            Full AI Reading &rarr;
          </button>
        </div>
      </div>

      <div className="big-three-grid">
        {items.map((item) => {
          const isHighlighted = highlightRole === 'big_three' || highlightRole === item.role;
          return (
            <article
              key={item.role}
              className={
                isHighlighted ? 'big-three-card big-three-card-highlighted' : 'big-three-card'
              }
            >
              <div className="big-three-card-top">
                <span className="big-three-role">{item.heading}</span>
                <span className="big-three-element">
                  {item.copy.element} &middot; {item.copy.modality}
                </span>
              </div>
              <div className="big-three-sign-row">
                <span className="big-three-glyph" aria-hidden="true">
                  {item.copy.glyph}
                </span>
                <div>
                  <div className="big-three-sign">{item.copy.label}</div>
                  <div className="big-three-meta mono">{item.formattedPosition}</div>
                </div>
              </div>
              <div className="big-three-archetype">{item.copy.archetype} &mdash; {item.subtitle}</div>
              <p className="big-three-text">{item.summary}</p>
            </article>
          );
        })}

        {rising ? (
          <article
            className={
              isRisingHighlighted ? 'big-three-card big-three-card-highlighted' : 'big-three-card'
            }
          >
            <div className="big-three-card-top">
              <span className="big-three-role">{rising.heading}</span>
              <span className="big-three-element">
                {rising.copy.element} &middot; {rising.copy.modality}
              </span>
            </div>
            <div className="big-three-sign-row">
              <span className="big-three-glyph" aria-hidden="true">
                {rising.copy.glyph}
              </span>
              <div>
                <div className="big-three-sign">{rising.copy.label}</div>
                <div className="big-three-meta mono">{rising.formattedPosition}</div>
              </div>
            </div>
            <div className="big-three-archetype">
              {rising.copy.archetype} &mdash; {rising.subtitle}
            </div>
            <p className="big-three-text">{rising.summary}</p>
          </article>
        ) : (
          <article
            className={
              isRisingHighlighted
                ? 'big-three-card big-three-card-muted big-three-card-highlighted'
                : 'big-three-card big-three-card-muted'
            }
          >
            <div className="big-three-card-top">
              <span className="big-three-role">Rising Sign</span>
              <span className="big-three-element">Birth Time Required</span>
            </div>
            <div className="big-three-sign">Unknown Time</div>
            <p className="big-three-text">
              Your Rising sign (Ascendant) shifts roughly every 2 hours. Uncheck &ldquo;Unknown
              birth time&rdquo; and enter your exact birth time to unlock your Rising sign and
              house cusps.
            </p>
          </article>
        )}
      </div>
    </section>
  );
}

interface ServiceItem {
  engine: AskEngine;
  title: string;
  tag: string;
  description: string;
}

const SERVICE_ITEMS: readonly ServiceItem[] = [
  {
    engine: 'natal',
    title: 'Natal Birth Chart',
    tag: 'DE441 Precision',
    description:
      'Exact planetary degrees, essential dignities, 5 house systems, Tropical or Sidereal (Lahiri) zodiac, and automatic pattern detection.',
  },
  {
    engine: 'synastry',
    title: 'Synastry Compatibility',
    tag: 'Bi-Wheel SVG',
    description:
      'Overlay two birth charts with mutual house placements, tight cross-aspects, and automatic double-whammy detection.',
  },
  {
    engine: 'transits',
    title: 'Live Transits & Alerts',
    tag: 'Time Machine',
    description:
      'Scrub past or future skies against your natal chart and get Pro weekly emails for exact (≤ 1.0°) peak transits.',
  },
  {
    engine: 'progressions',
    title: 'Secondary Progressions',
    tag: 'Life Cycles',
    description:
      'Track slow inner evolution using the classic day-for-a-year method, including progressed Moon phases and angles.',
  },
  {
    engine: 'solar_return',
    title: 'Solar Return',
    tag: 'Year Ahead',
    description:
      'Pinpoint your exact birthday Sun Return instant to under 0.001 arcseconds with optional relocation city support.',
  },
  {
    engine: 'composite',
    title: 'Composite Midpoint Chart',
    tag: 'Relationship',
    description:
      'Calculate the true shortest-arc midpoint chart for any partnership to study the dynamic of the relationship itself.',
  },
];

const HOME_FAQS: ReadonlyArray<{ q: string; a: string }> = [
  {
    q: 'Is NatalisChart free to use?',
    a: 'Yes. Unlimited birth chart calculations across all 6 engines, Tropical and Sidereal zodiacs, 5 house systems, SVG/PNG/Markdown exports, and up to 2 Cloud Vault charts are free forever with no signup needed to calculate. A verified free account also unlocks 1 monthly AI Visual Digest preview and 2 grounded Chart Q&A questions.',
  },
  {
    q: 'How accurate are NatalisChart calculations?',
    a: 'Every chart runs on the Swiss Ephemeris DE441 planetary engine for sub-arcsecond precision across years 1800–2399, paired with offline IANA timezone resolution and 237,860+ GeoNames cities plus OpenStreetMap fallback for smaller towns and villages.',
  },
  {
    q: 'Does it support Sidereal (Lahiri) charts and Whole Sign houses?',
    a: 'Yes. Switch freely between Tropical and Sidereal (Lahiri ayanamsa) zodiacs and choose Placidus, Whole Sign, Equal, Koch, or Porphyry houses at no cost on every plan.',
  },
  {
    q: 'Can I get a full printable PDF report without a subscription?',
    a: 'Yes. The $4.99 One-Time Chart Pass includes 3 full Deep Dive AI readings across any engine, 25 grounded Q&A credits that never expire, and crisp printable PDF reports — with zero recurring billing.',
  },
  {
    q: 'Is my birth data kept private?',
    a: 'Yes. Guest charts stay strictly inside your browser (IndexedDB). We run zero advertising pixels or cross-site tracking cookies, our astronomical backend is open-source (AGPL-3.0), and signed-in accounts can permanently delete their Cloud Vault anytime.',
  },
];

interface HomeShowcaseSectionProps {
  seoRoute?: SeoRouteConfig | null;
  onSelectEngine: (engine: AskEngine) => void;
  onNavigate: (path: string) => void;
}

export function HomeShowcaseSection({
  seoRoute,
  onSelectEngine,
  onNavigate,
}: HomeShowcaseSectionProps) {
  const faqHeading = seoRoute
    ? `${seoRoute.shortLabel} — Frequently Asked Questions`
    : 'Frequently Asked Questions';
  const faqItems = seoRoute ? seoRoute.faqs : HOME_FAQS;

  return (
    <div className="home-showcase no-print">
      <section className="card showcase-block" aria-labelledby="services-heading">
        <div className="showcase-head">
          <span className="welcome-hero-eyebrow">What NatalisChart Offers</span>
          <h3 id="services-heading">6 Precision Astrology Engines in One Workbench</h3>
          <p className="muted">
            Click any engine below to switch immediately — every calculation is free, with optional
            AI interpretations and printable PDFs.
          </p>
        </div>

        <div className="services-grid">
          {SERVICE_ITEMS.map((item) => (
            <button
              key={item.engine}
              type="button"
              className="service-card"
              onClick={() => onSelectEngine(item.engine)}
            >
              <div className="service-card-top">
                <span className="service-card-title">{item.title}</span>
                <span className="billing-plan-badge">{item.tag}</span>
              </div>
              <p className="service-card-desc">{item.description}</p>
              <span className="service-card-cta">Open {item.title} &rarr;</span>
            </button>
          ))}
        </div>
      </section>

      <section className="card showcase-block" aria-labelledby="how-it-works-heading">
        <div className="showcase-head">
          <span className="welcome-hero-eyebrow">Simple 3-Step Workflow</span>
          <h3 id="how-it-works-heading">How NatalisChart Works</h3>
        </div>

        <div className="steps-grid">
          <div className="step-card">
            <span className="step-num mono">01</span>
            <h4>Enter Birth Details</h4>
            <p className="muted">
              Search 237,860+ cities, small towns, and barangays worldwide. Timezone and exact
              coordinates resolve automatically — or paste DMS coordinates manually.
            </p>
          </div>
          <div className="step-card">
            <span className="step-num mono">02</span>
            <h4>Explore Your Interactive Wheel</h4>
            <p className="muted">
              Hover or tap any planet to inspect dignities, house rulers, exact aspects, and
              geometric patterns across Tropical or Sidereal zodiacs.
            </p>
          </div>
          <div className="step-card">
            <span className="step-num mono">03</span>
            <h4>Stream AI Readings &amp; Print PDFs</h4>
            <p className="muted">
              Generate grounded interpretations strictly tied to your chart math, ask follow-up
              questions, save charts to your Cloud Vault, and export clean PDF reports.
            </p>
          </div>
        </div>
      </section>

      {(!seoRoute || seoRoute.engine === 'natal') && (
        <section className="card showcase-block" aria-labelledby="ai-overview-guide-heading">
          <div className="showcase-head">
            <span className="welcome-hero-eyebrow">Quick Guide</span>
            <h3 id="ai-overview-guide-heading">What Is a Natal Birth Chart?</h3>
            <p className="muted">
              A <strong>natal birth chart</strong> is an exact astronomical snapshot of the sky at
              the date, time, and city of your birth &mdash; mapping where the Sun, Moon, planets,
              and 12 astrological house cusps stood from your perspective on Earth.
            </p>
          </div>

          <div className="ai-overview-grid">
            <div className="sign-guide-card">
              <h4>What You Need to Calculate One</h4>
              <ul>
                <li>
                  <strong>Birth date</strong> (month, day, and year)
                </li>
                <li>
                  <strong>Exact birth time</strong> (to the minute; without it, Rising sign and
                  house cusps cannot be pinned down &mdash; Unknown Time mode handles this cleanly)
                </li>
                <li>
                  <strong>Birth location</strong> (auto-resolved across 237,860+ GeoNames cities
                  plus OpenStreetMap fallback for small towns and villages)
                </li>
              </ul>
            </div>

            <div className="sign-guide-card">
              <h4>What&rsquo;s Included in Your Free Natal Chart Report</h4>
              <ul>
                <li>
                  <strong>Exact planetary degrees &amp; dignities</strong> via Swiss Ephemeris DE441
                </li>
                <li>
                  <strong>5 house systems</strong> (Placidus, Whole Sign, Equal, Koch, Porphyry)
                </li>
                <li>
                  <strong>Major &amp; minor aspects</strong> plus Grand Trine, T-Square, Yod &amp;
                  Stellium pattern detection
                </li>
                <li>
                  <strong>Tropical &amp; Sidereal (Lahiri)</strong> zodiacs free on every chart
                </li>
              </ul>
            </div>
          </div>

          <div className="showcase-head" style={{ marginTop: '1.1rem' }}>
            <span className="welcome-hero-eyebrow">Explore All 12 Signs</span>
            <h4>Sun, Moon &amp; Rising Sign Guides</h4>
          </div>
          <div className="sign-guide-links-grid">
            {ZODIAC_SIGN_SLUGS.map((slug) => {
              const c = BIG_THREE_BY_SIGN[slug];
              return (
                <a
                  key={`sun-${slug}`}
                  href={`/sun-sign/${slug}`}
                  className="btn-chip"
                  onClick={(e) => {
                    e.preventDefault();
                    onNavigate(`/sun-sign/${slug}`);
                  }}
                >
                  {c.glyph} {c.label} Sun
                </a>
              );
            })}
            {ZODIAC_SIGN_SLUGS.map((slug) => {
              const c = BIG_THREE_BY_SIGN[slug];
              return (
                <a
                  key={`moon-${slug}`}
                  href={`/moon-sign/${slug}`}
                  className="btn-chip"
                  onClick={(e) => {
                    e.preventDefault();
                    onNavigate(`/moon-sign/${slug}`);
                  }}
                >
                  {c.glyph} {c.label} Moon
                </a>
              );
            })}
            {ZODIAC_SIGN_SLUGS.map((slug) => {
              const c = BIG_THREE_BY_SIGN[slug];
              return (
                <a
                  key={`rising-${slug}`}
                  href={`/rising-sign/${slug}`}
                  className="btn-chip"
                  onClick={(e) => {
                    e.preventDefault();
                    onNavigate(`/rising-sign/${slug}`);
                  }}
                >
                  {c.glyph} {c.label} Rising
                </a>
              );
            })}
          </div>
        </section>
      )}

      <section className="card showcase-block" aria-labelledby="home-faq-heading">
        <div className="showcase-head">
          <span className="welcome-hero-eyebrow">FAQ</span>
          <h3 id="home-faq-heading">{faqHeading}</h3>
        </div>

        <div className="faq-list">
          {faqItems.map((item) => (
            <details key={item.q} className="faq-item">
              <summary>{item.q}</summary>
              <p>{item.a}</p>
            </details>
          ))}
        </div>
      </section>

      <section className="card showcase-cta-strip" aria-label="Explore plans and pricing">
        <div>
          <h3>Ready for Full Deep Dive Readings &amp; Printable PDF Reports?</h3>
          <p className="muted">
            Start free with unlimited charts, grab a $4.99 One-Time Chart Pass with no
            subscription, or unlock Natalis Pro for 60 monthly readings and weekly exact transit
            alerts.
          </p>
        </div>
        <div className="welcome-hero-actions">
          <button
            type="button"
            className="btn-gold-solid"
            onClick={() => onNavigate('/pricing')}
          >
            Compare Plans &amp; Pricing &rarr;
          </button>
        </div>
      </section>
    </div>
  );
}
