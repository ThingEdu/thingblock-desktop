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
  onProduct,
  onDevices,
  onBackToEditor,
  recent,
}: {
  tiles: TileId[];
  offline: boolean;
  /** `null` until the list has really been read: a number that is not known is not shown. */
  count: { n: number; on: number } | null;
  onProduct: (id: ProductId) => void | Promise<unknown>;
  onDevices: () => void;
  /** Given while a programming window from before the session ran out is still open. */
  onBackToEditor?: () => Promise<void>;
  /** "Bài gần đây", between the products and the devices. */
  recent?: ReactNode;
}) {
  useLang();
  const devices = tiles.includes('devices');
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
        <>
          <h2 className="te-content-title">{t('home.tile.devices')}</h2>
          <DeviceBand
            title={t('band.title')}
            line={count ? t(count.n === 1 ? 'band.countOne' : 'band.count', { n: count.n, on: count.on }) : undefined}
            disabled={offline}
            onPress={onDevices}
          />
        </>
      )}
    </div>
  );
}
