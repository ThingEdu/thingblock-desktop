import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';

import { Button } from './button';
import { cleanCode, CodeField, Form, PasswordField, TextField } from './fields';

function Code({ onValue }: { onValue?: (v: string) => void }) {
  const [code, setCode] = useState('');
  return (
    <CodeField
      label="Mã"
      value={code}
      onChange={(v) => {
        setCode(v);
        onValue?.(v);
      }}
    />
  );
}

const cells = () => Array.from(document.querySelectorAll('.te-code-cell')).map((c) => c.textContent);

describe('code field', () => {
  it('keeps upper-case letters and digits, six at most', () => {
    expect(cleanCode('ab-12 cd99')).toBe('AB12CD');
    expect(cleanCode('âđ!é')).toBe('ADE');
  });

  it('upper-cases and filters what is typed, one box per character', async () => {
    render(<Code />);
    await userEvent.type(screen.getByLabelText('Mã'), 'a1 -b?');
    expect(screen.getByLabelText('Mã')).toHaveValue('A1B');
    expect(cells()).toEqual(['A', '1', 'B', '', '', '']);
    expect(document.querySelectorAll('.te-code-cell')[3]).toHaveClass('te-code-current');
  });

  it('takes a pasted code with spaces and hyphens whole', async () => {
    const onValue = vi.fn();
    render(<Code onValue={onValue} />);
    await userEvent.click(screen.getByLabelText('Mã'));
    await userEvent.paste(' 912-4kd ');
    expect(onValue).toHaveBeenLastCalledWith('9124KD');
  });
});

describe('text and password fields', () => {
  it('ties the label and the error to the input', () => {
    render(<TextField label="Email" value="x" onChange={() => undefined} error="Sai." />);
    const input = screen.getByLabelText('Email');
    expect(input).toHaveAttribute('aria-invalid', 'true');
    expect(input).toHaveAccessibleDescription('Sai.');
    expect(screen.getByRole('alert')).toHaveTextContent('Sai.');
  });

  it('shows and hides the password', async () => {
    render(<PasswordField label="Mật khẩu" value="abc" onChange={() => undefined} showLabel="Hiện" hideLabel="Ẩn" />);
    expect(screen.getByLabelText('Mật khẩu')).toHaveAttribute('type', 'password');
    await userEvent.click(screen.getByRole('button', { name: 'Hiện' }));
    expect(screen.getByLabelText('Mật khẩu')).toHaveAttribute('type', 'text');
    expect(screen.getByRole('button', { name: 'Ẩn' })).toBeInTheDocument();
  });
});

describe('form', () => {
  it('sends once on Enter or double click, and locks the button until done', async () => {
    let finish!: () => void;
    const send = vi.fn(() => new Promise<void>((r) => (finish = r)));
    render(
      <Form onSubmit={send}>
        <TextField label="Email" value="a@b.c" onChange={() => undefined} />
        <Button type="submit">Gửi mã</Button>
      </Form>,
    );
    await userEvent.type(screen.getByLabelText('Email'), '{Enter}{Enter}');
    await userEvent.dblClick(screen.getByRole('button', { name: 'Gửi mã' }));
    expect(send).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Gửi mã' })).toBeDisabled();
    finish();
    await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Gửi mã' })).toBeEnabled());
  });
});
