// SPDX-License-Identifier: AGPL-3.0-or-later

import type { ReactNode } from 'react';
import type { AskFocusContext, WheelHighlight } from '../types/chart';
import { parseInlineAstroRefs } from '../utils/inlineRefs';

interface MarkdownProseProps {
  text: string;
  trailing?: ReactNode;
  onHoverRef?: (hl: WheelHighlight | null) => void;
  onClickRef?: (focus: AskFocusContext) => void;
  unknownTime?: boolean;
}

function renderWithAstroRefs(
  plain: string,
  keyPrefix: string,
  onHoverRef?: (hl: WheelHighlight | null) => void,
  onClickRef?: (focus: AskFocusContext) => void,
  unknownTime = false,
): ReactNode {
  if (!onHoverRef && !onClickRef) {
    return plain;
  }
  const segments = parseInlineAstroRefs(plain, unknownTime);
  if (segments.length === 1 && segments[0]?.kind === 'text') {
    return plain;
  }
  return segments.map((seg, i) => {
    if (seg.kind === 'text') {
      return <span key={`${keyPrefix}-t-${i}`}>{seg.value}</span>;
    }
    return (
      <button
        key={`${keyPrefix}-r-${i}`}
        type="button"
        className="inline-astro-pill"
        onMouseEnter={() => onHoverRef?.(seg.highlight)}
        onMouseLeave={() => onHoverRef?.(null)}
        onFocus={() => onHoverRef?.(seg.highlight)}
        onBlur={() => onHoverRef?.(null)}
        onClick={(e) => {
          e.stopPropagation();
          onClickRef?.(seg.focusContext);
        }}
        title={`Highlight on wheel & ask about ${seg.focusContext.label}`}
      >
        {seg.display}
      </button>
    );
  });
}

function renderInline(
  text: string,
  onHoverRef?: (hl: WheelHighlight | null) => void,
  onClickRef?: (focus: AskFocusContext) => void,
  unknownTime = false,
): ReactNode[] {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`|\*[^*\n]+\*)/g);
  return parts.map((part, idx) => {
    if (part.startsWith('**') && part.endsWith('**') && part.length > 4) {
      return (
        <strong key={idx}>
          {renderWithAstroRefs(part.slice(2, -2), `b-${idx}`, onHoverRef, onClickRef, unknownTime)}
        </strong>
      );
    }
    if (part.startsWith('`') && part.endsWith('`') && part.length > 2) {
      return <code key={idx}>{part.slice(1, -1)}</code>;
    }
    if (part.startsWith('*') && part.endsWith('*') && part.length > 2) {
      return (
        <em key={idx}>
          {renderWithAstroRefs(part.slice(1, -1), `i-${idx}`, onHoverRef, onClickRef, unknownTime)}
        </em>
      );
    }
    return (
      <span key={idx}>
        {renderWithAstroRefs(part, `s-${idx}`, onHoverRef, onClickRef, unknownTime)}
      </span>
    );
  });
}

const HR_RE = /^(?:-{3,}|\*{3,}|_{3,})$/;
const TABLE_SEP_RE = /^\|?(?:\s*:?-{3,}:?\s*\|)+\s*:?-{3,}:?\s*\|?$/;

function splitTableRow(line: string): string[] {
  const trimmed = line.trim();
  const withoutLeading = trimmed.startsWith('|') ? trimmed.slice(1) : trimmed;
  const withoutEdges = withoutLeading.endsWith('|')
    ? withoutLeading.slice(0, -1)
    : withoutLeading;
  return withoutEdges.split('|').map((cell) => cell.trim());
}

/**
 * Lightweight, XSS-safe Markdown block renderer (zero `dangerouslySetInnerHTML`)
 * with optional bi-directional inline astrological pills for Mini-Wheel highlighting.
 */
export function MarkdownProse({
  text,
  trailing,
  onHoverRef,
  onClickRef,
  unknownTime = false,
}: MarkdownProseProps) {
  const lines = text.split(/\r?\n/);
  const blocks: ReactNode[] = [];
  let listItems: string[] = [];

  const flushList = (keyPrefix: number) => {
    if (listItems.length === 0) return;
    blocks.push(
      <ul key={`ul-${keyPrefix}`} className="md-list">
        {listItems.map((item, idx) => (
          <li key={idx}>{renderInline(item, onHoverRef, onClickRef, unknownTime)}</li>
        ))}
      </ul>,
    );
    listItems = [];
  };

  for (let idx = 0; idx < lines.length; idx += 1) {
    const rawLine = lines[idx] ?? '';
    const line = rawLine.trim();
    if (!line) {
      flushList(idx);
      continue;
    }

    if (HR_RE.test(line)) {
      flushList(idx);
      blocks.push(<hr key={`hr-${idx}`} className="md-hr" />);
      continue;
    }

    // Markdown pipe table: header row + separator row + consecutive data rows.
    const nextLine = (lines[idx + 1] ?? '').trim();
    if (line.includes('|') && nextLine && TABLE_SEP_RE.test(nextLine)) {
      flushList(idx);
      const headerCells = splitTableRow(line);
      const bodyRows: string[][] = [];
      let rowIdx = idx + 2;
      while (rowIdx < lines.length) {
        const candidate = (lines[rowIdx] ?? '').trim();
        if (!candidate || !candidate.includes('|')) {
          break;
        }
        bodyRows.push(splitTableRow(candidate));
        rowIdx += 1;
      }
      blocks.push(
        <div key={`tbl-${idx}`} className="md-table-wrap">
          <table className="md-table">
            <thead>
              <tr>
                {headerCells.map((cell, cIdx) => (
                  <th key={cIdx} scope="col">
                    {renderInline(cell, onHoverRef, onClickRef, unknownTime)}
                  </th>
                ))}
              </tr>
            </thead>
            {bodyRows.length > 0 && (
              <tbody>
                {bodyRows.map((row, rIdx) => (
                  <tr key={rIdx}>
                    {headerCells.map((_, cIdx) => (
                      <td key={cIdx}>
                        {renderInline(row[cIdx] ?? '', onHoverRef, onClickRef, unknownTime)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            )}
          </table>
        </div>,
      );
      idx = rowIdx - 1;
      continue;
    }

    if (line.startsWith('#### ')) {
      flushList(idx);
      blocks.push(<h5 key={idx}>{renderInline(line.slice(5), onHoverRef, onClickRef, unknownTime)}</h5>);
      continue;
    }
    if (line.startsWith('### ')) {
      flushList(idx);
      blocks.push(<h4 key={idx}>{renderInline(line.slice(4), onHoverRef, onClickRef, unknownTime)}</h4>);
      continue;
    }
    if (line.startsWith('## ')) {
      flushList(idx);
      blocks.push(<h3 key={idx}>{renderInline(line.slice(3), onHoverRef, onClickRef, unknownTime)}</h3>);
      continue;
    }
    if (line.startsWith('# ')) {
      flushList(idx);
      blocks.push(
        <h2 key={idx} className="md-h1">
          {renderInline(line.slice(2), onHoverRef, onClickRef, unknownTime)}
        </h2>,
      );
      continue;
    }
    if (line.startsWith('- ') || line.startsWith('* ')) {
      listItems.push(line.slice(2).trim());
      continue;
    }
    flushList(idx);
    blocks.push(<p key={idx}>{renderInline(line, onHoverRef, onClickRef, unknownTime)}</p>);
  }
  flushList(lines.length);

  return (
    <div className="md-prose">
      {blocks}
      {trailing}
    </div>
  );
}
