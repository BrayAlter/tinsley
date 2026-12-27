import type { ReactNode } from 'react';
import { cx, fmtNumber, text } from '../format';
import { Icon } from './Icons';
import type { IconName } from './Icons';
import { ItemIcon } from './CatalogBits';
import { BrandEmblem } from './Brand';

export interface MailTileItem {
  item_id: string | number;
  name: string;
  category: string | null;
  rarity: number | null;
  count: number;
  icon_url: string | null;
}

export function MailItemTiles({ items, label }: { items: MailTileItem[]; label: string }) {
  return (
    <ul className="sp-enclosed-list" aria-label={label}>
      {items.map((item) => (
        <li className="sp-enclosed-item" key={text(item.item_id)}>
          <ItemIcon
            item={{ id: item.item_id, name: item.name, category: item.category, rarity: item.rarity, icon_url: item.icon_url }}
            size="sm"
          />
          <span className="sp-enclosed-text">
            <span className="sp-enclosed-name" title={item.name}>{item.name}</span>
            {item.category ? <span className="sp-enclosed-cat">{item.category.replace(/_/g, ' ')}</span> : null}
          </span>
          <span className="sp-enclosed-qty mono" title={`Quantity ${fmtNumber(item.count, true)}`}>
            ×{fmtNumber(item.count, true)}
          </span>
        </li>
      ))}
    </ul>
  );
}

/**
 * Approved Sparrow Post postcard, shared with Welcome Mail previews.
 * Sparrow Post keeps the original in-game mailbox semantics; Welcome Mail
 * overrides the labels so a draft is never presented as delivered or sealed.
 */
export function MailPostcard({
  subject,
  body,
  recipientLine,
  senderLine = 'Sender · Sparrow Post',
  timeLine = 'Delivered on send',
  attachments,
  enclosedCount,
  hasErrors,
  footerLeft,
  footerIcon = 'clock',
  sealTitle = 'BLUEPRINT seal — applied when the mail is dispatched',
  sealLine = 'Sealed on send',
  sealSub = 'BLUEPRINT',
  ariaLabel = 'In-game mail preview',
  className,
}: {
  subject: string;
  body: string;
  recipientLine: string;
  senderLine?: string;
  timeLine?: string;
  attachments: MailTileItem[];
  enclosedCount?: number;
  hasErrors?: boolean;
  footerLeft: ReactNode;
  footerIcon?: IconName;
  sealTitle?: string;
  sealLine?: string;
  sealSub?: string;
  ariaLabel?: string;
  className?: string;
}) {
  return (
    <article className={cx('sp-postcard', hasErrors && 'has-errors', className)} aria-label={ariaLabel}>
      <header className="sp-postcard-head">
        <div className="sp-postcard-brand">
          <span className="sp-postcard-title">Sparrow Post</span>
          <span className="sp-postcard-from">{senderLine}</span>
        </div>
        <div className="sp-postcard-corner">
          <span className="sp-postcard-to">{recipientLine}</span>
          <span className="sp-postcard-time">{timeLine}</span>
        </div>
      </header>

      <div className="sp-postcard-letter">
        <h3 className={cx('sp-postcard-subject', !subject.trim() && 'is-empty')}>{subject.trim() || 'Subject line'}</h3>
        <div className={cx('sp-postcard-body', !body && 'is-empty')}>
          {body || 'Your message appears here exactly as players will read it in their mailbox.'}
        </div>
      </div>

      {attachments.length > 0 ? (
        <div className="sp-postcard-enclosed">
          <span className="sp-enclosed-label">
            <Icon name="gift" size={12} />
            Enclosed · {enclosedCount ?? attachments.length}
          </span>
          <MailItemTiles items={attachments} label="Preview of attached items" />
        </div>
      ) : null}

      <footer className="sp-postcard-foot">
        <span className="sp-postcard-expiry">
          <Icon name={footerIcon} size={13} />
          {footerLeft}
        </span>
        <span className="sp-seal" title={sealTitle}>
          <span className="sp-seal-wax" aria-hidden="true">
            <BrandEmblem size={22} />
          </span>
          <span className="sp-seal-text" aria-hidden="true">
            <span className="sp-seal-line">{sealLine}</span>
            <span className="sp-seal-sub mono">{sealSub}</span>
          </span>
        </span>
      </footer>
    </article>
  );
}
