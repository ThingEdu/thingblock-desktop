import notebookArt from './ui/assets/product-notebook.webp';
import remoteArt from './ui/assets/product-remote.webp';
import thingblockArt from './ui/assets/product-thingblock.webp';
import type { Key } from './i18n';
import type { IconName } from './ui';

export type ProductId = 'thingblock' | 'notebook' | 'remote';

/** The three products, side by side and equal, in this order. */
export const PRODUCTS: readonly {
  id: ProductId;
  name: Key;
  line: Key;
  icon: IconName;
  art: string;
  tone: 'blue' | 'orange' | 'teal';
  /** Opens in the browser. */
  external?: boolean;
}[] = [
  { id: 'thingblock', name: 'home.tile.thingblock', line: 'product.thingblock.line', icon: 'blocks', art: thingblockArt, tone: 'blue' },
  { id: 'notebook', name: 'home.tile.notebook', line: 'product.notebook.line', icon: 'book', art: notebookArt, tone: 'orange', external: true },
  { id: 'remote', name: 'home.tile.remote', line: 'product.remote.line', icon: 'car', art: remoteArt, tone: 'teal' },
];
