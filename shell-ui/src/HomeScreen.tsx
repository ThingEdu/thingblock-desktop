import { type ReactNode } from 'react';

import { t, useLang } from './i18n';
import { PRODUCTS, type ProductId } from './products';
import type { TileId } from './tiles';
import { DeviceBand, ProductCard, Products } from './ui';
import { UnsavedWork } from './UnsavedWork';

/** Signed in: the products side by side, the class devices apart underneath. */
export function HomeScreen({
  tiles,
  offline,
  count,
  location,
  notOpen,
  noLocations,
  onProduct,
  onDevices,
  onBackToEditor,
  recent,
}: {
  tiles: TileId[];
  offline: boolean;
  /** `null` until the list has really been read: a number that is not known is not shown. */
  count: { n: number; on: number } | null;
  /** The location the numbers are of. */
  location?: string | null;
  /** No location could be opened: there are no numbers to give. */
  notOpen?: boolean;
  /** The account has no location at all. */
  noLocations?: boolean;
  onProduct: (id: ProductId) => void | Promise<unknown>;
  onDevices: () => void;
  /** Given while a programming window from before the session ran out is still open. */
  onBackToEditor?: () => Promise<void>;
  /** "Bài gần đây", between the products and the devices. */
  recent?: ReactNode;
}) {
  useLang();
  const devices = tiles.includes('devices');
  const counted = count && t(count.n === 1 ? 'band.countOne' : 'band.count', { n: count.n, on: count.on });
  const line = notOpen
    ? t(noLocations ? 'devices.location.none' : 'devices.location.notOpen')
    : counted && (location ? `${location} · ${counted}` : counted);
  return (
    <div className="te-content">
      {onBackToEditor && (
        <div className="te-session-ended" role="status">
          <UnsavedWork onBack={onBackToEditor} />
        </div>
      )}
      <h2 className="te-content-title">{t('products.title')}</h2>
      <Products>
        {PRODUCTS.filter((p) => tiles.includes(p.id)).map((p) => (
          <ProductCard
            key={p.id}
            art={p.art}
            tone={p.tone}
            name={t(p.name)}
            line={t(p.line)}
            external={p.external}
            disabled={p.id === 'notebook' && offline}
            onPress={() => onProduct(p.id)}
          />
        ))}
      </Products>
      {recent}
      {devices && (
        <DeviceBand
          title={t('band.title')}
          line={line ?? undefined}
          disabled={offline}
          onPress={onDevices}
        />
      )}
    </div>
  );
}
