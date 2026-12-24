import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import {
  Brand,
  DeviceBand,
  EmptyState,
  ICON_PATHS,
  Icon,
  ProductCard,
  Row,
  SignInCard,
  SkeletonList,
  StatusDot,
} from './index';

describe('product card and devices strip', () => {
  it('without onPress they only introduce', () => {
    render(
      <>
        <ProductCard art="a.webp" tone="blue" name="ThingBlock" line="Kéo thả." />
        <DeviceBand title="Thiết bị thông minh" />
      </>,
    );
    expect(screen.queryByRole('button')).toBeNull();
    expect(document.querySelector('[data-icon="arrow"]')).toBeNull();
  });

  it('cannot be pressed when disabled, and marks what opens in the browser', async () => {
    const press = vi.fn();
    render(<ProductCard art="a.webp" tone="orange" name="Thing Notebook" line="Sổ tay." external disabled onPress={press} />);
    await userEvent.click(screen.getByRole('button', { name: /Thing Notebook/ }));
    expect(press).not.toHaveBeenCalled();
    expect(document.querySelector('[data-icon="ext"]')).not.toBeNull();
  });
});

describe('rows and states', () => {
  it('a row without onPress has nothing to press', () => {
    render(<Row icon="bulb" title="Đèn bàn" subtitle={<StatusDot tone="ok">Bật</StatusDot>} />);
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.getByText('Bật')).toBeInTheDocument();
  });

  it('a device whose state is unknown has only its name: no line, no dot', () => {
    render(<Row icon="hub" title="Bộ điều khiển trung tâm" />);
    expect(document.querySelector('.te-row-text')).toHaveTextContent(/^Bộ điều khiển trung tâm$/);
    expect(document.querySelector('.te-row-text small, .te-dot')).toBeNull();
  });

  it('a failed load is announced and can be retried', async () => {
    const retry = vi.fn();
    render(<EmptyState icon="alert" error title="Chưa kết nối được thiết bị" actionLabel="Thử lại" onAction={retry} />);
    expect(screen.getByRole('alert')).toHaveTextContent('Chưa kết nối được thiết bị');
    await userEvent.click(screen.getByRole('button', { name: 'Thử lại' }));
    expect(retry).toHaveBeenCalledTimes(1);
  });

  it('the skeleton has one row per width', () => {
    render(<SkeletonList widths={[62, 38, 44]} />);
    expect(document.querySelectorAll('.te-row')).toHaveLength(3);
  });

  it('the mark is a file of the app, and the column has a back button only when asked', () => {
    render(
      <>
        <Brand />
        <SignInCard>x</SignInCard>
      </>,
    );
    expect(document.querySelector('.te-mark img')!.getAttribute('src')).not.toMatch(/^(data|https?):/);
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('every icon draws its path', () => {
    for (const name of Object.keys(ICON_PATHS) as (keyof typeof ICON_PATHS)[]) {
      const { container, unmount } = render(<Icon name={name} />);
      const drawn = Array.from(container.querySelectorAll('path'), (p) => p.getAttribute('d'));
      expect(drawn).toEqual([...ICON_PATHS[name]]);
      unmount();
    }
  });
});
