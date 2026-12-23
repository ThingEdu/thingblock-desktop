// Sample screens built only from `ui/`. Texts are placeholders, not the app's translations.
// Pick one with `?s=guest|in|devices|loading|empty|account|forgot|reset|dialog`.
import { useState } from 'react';
import { createRoot } from 'react-dom/client';

import {
  AccountColumn,
  Avatar,
  Button,
  CodeField,
  Columns,
  Dialog,
  EmptyState,
  Form,
  HomeLayout,
  LinkButton,
  ListCard,
  Menu,
  NavBar,
  NetworkBanner,
  PasswordField,
  Profile,
  Row,
  ScreenBody,
  SectionHeader,
  SegmentedControl,
  SignInCard,
  SkeletonList,
  StatusDot,
  Switch,
  TextField,
  Tile,
  TopBar,
  useToast,
} from '..';

const LANGS = [
  { value: 'vi', label: 'Tiếng Việt' },
  { value: 'en', label: 'English' },
] as const;
const noop = () => undefined;

function Preview() {
  const screen = new URLSearchParams(location.search).get('s') ?? 'guest';
  const [lang, setLang] = useState<'vi' | 'en'>('vi');
  const [text, setText] = useState('');
  const [code, setCode] = useState('912');
  const [on, setOn] = useState(true);
  const { toast, showToast } = useToast();
  const toastNow = () => showToast('Đã mở trình duyệt.');

  const tiles = (signed: boolean) => (
    <>
      <Tile icon="blocks" name="ThingBlock" wide onPress={toastNow} />
      <Tile icon="hub" name="Thiết bị" lockedLabel={signed ? undefined : 'Cần đăng nhập'} onPress={toastNow} />
      <Tile icon="book" name="Sổ tay" external lockedLabel={signed ? undefined : 'Cần đăng nhập'} onPress={toastNow} />
    </>
  );
  const password = (label: string, error?: string) => (
    <PasswordField label={label} value={text} onChange={setText} error={error} showLabel="Hiện" hideLabel="Ẩn" />
  );

  let body;
  if (screen === 'devices' || screen === 'loading' || screen === 'empty') {
    body = (
      <>
        <NavBar backLabel="Quay lại" onBack={noop} title="Thiết bị" />
        {screen === 'empty' ? (
          <EmptyState icon="hub" title="Chưa có thiết bị" hint="Thêm bằng app ThingEdu trên điện thoại." />
        ) : (
          <ScreenBody busy={screen === 'loading'}>
            <Columns>
              {screen === 'loading' ? (
                <>
                  <SkeletonList widths={[62, 38, 44, 55]} />
                  <SkeletonList widths={[46, 58, 40]} />
                </>
              ) : (
                <>
                  <div>
                    <SectionHeader>Phòng STEM</SectionHeader>
                    <ListCard>
                      <Row icon="hub" title="Bộ điều khiển trung tâm" subtitle={<StatusDot tone="ok">Đã kết nối</StatusDot>} />
                      <Row
                        icon="bulb"
                        title="Đèn bàn 1"
                        subtitle={<StatusDot tone={on ? 'ok' : 'off'}>{on ? 'Bật' : 'Tắt'}</StatusDot>}
                        trailing={<Switch checked={on} label="Đèn bàn 1" onToggle={() => setOn(!on)} />}
                      />
                    </ListCard>
                  </div>
                  <div>
                    <SectionHeader>Phòng Robot</SectionHeader>
                    <ListCard>
                      <Row icon="swt" title="Công tắc quạt" subtitle={<StatusDot tone="off">Tắt</StatusDot>} />
                      <Row icon="plug" title="Ổ cắm sạc pin" subtitle={<StatusDot tone="ok">Bật</StatusDot>} />
                    </ListCard>
                  </div>
                </>
              )}
            </Columns>
          </ScreenBody>
        )}
      </>
    );
  } else if (screen === 'account' || screen === 'dialog') {
    body = (
      <>
        <NavBar backLabel="Quay lại" onBack={noop} />
        <ScreenBody>
          <AccountColumn>
            <Profile avatar={<Avatar name="Tên" />} name="Tên người dùng" email="ten@example.com" />
            <ListCard>
              <Row
                title="Ngôn ngữ"
                trailing={<SegmentedControl label="Ngôn ngữ" options={LANGS} value={lang} onChange={setLang} />}
              />
              <Row title="Phiên bản" trailing="1.0.0" />
            </ListCard>
            <ListCard>
              <Row title="Đăng xuất" onPress={noop} />
            </ListCard>
          </AccountColumn>
        </ScreenBody>
        <Dialog
          open={screen === 'dialog'}
          title="Đăng xuất?"
          onClose={noop}
          actions={[
            { label: 'Huỷ', onPress: noop },
            { label: 'Đăng xuất', onPress: noop },
          ]}
        />
      </>
    );
  } else {
    const signed = screen === 'in';
    body = (
      <>
        <TopBar
          center={signed ? <NetworkBanner>Chưa có mạng</NetworkBanner> : undefined}
          right={
            signed ? (
              <Avatar name="Tên" label="Tài khoản" onPress={noop} />
            ) : (
              <Menu
                trigger={LANGS.find((l) => l.value === lang)!.label}
                options={LANGS}
                value={lang}
                onSelect={setLang}
              />
            )
          }
        />
        <HomeLayout
          signedIn={signed}
          tiles={tiles(signed)}
          aside={
            signed ? undefined : screen === 'forgot' ? (
              <SignInCard title="Quên mật khẩu" backLabel="Quay lại" onBack={noop}>
                <Form onSubmit={noop}>
                  <TextField label="Email" placeholder="ten@email.com" value={text} onChange={setText} />
                  <Button type="submit">Gửi mã</Button>
                </Form>
              </SignInCard>
            ) : screen === 'reset' ? (
              <SignInCard title="Mật khẩu mới" backLabel="Quay lại" onBack={noop} email="ten@example.com">
                <Form onSubmit={noop}>
                  <CodeField label="Mã" value={code} onChange={setCode} />
                  {password('Mật khẩu mới')}
                  <Button type="submit">Đổi mật khẩu</Button>
                  <LinkButton onPress={toastNow}>Gửi lại mã</LinkButton>
                </Form>
              </SignInCard>
            ) : (
              <SignInCard>
                <Form onSubmit={noop}>
                  <TextField label="Email hoặc mã học sinh" value={text} onChange={setText} />
                  {password('Mật khẩu', 'Email hoặc mật khẩu chưa đúng.')}
                  <Button type="submit">Đăng nhập</Button>
                  <div>
                    <LinkButton>Quên mật khẩu?</LinkButton>
                    <LinkButton external>Tạo tài khoản</LinkButton>
                  </div>
                </Form>
              </SignInCard>
            )
          }
        />
      </>
    );
  }
  return (
    <div className="te-root">
      {body}
      {toast}
    </div>
  );
}

createRoot(document.getElementById('root')!).render(<Preview />);
