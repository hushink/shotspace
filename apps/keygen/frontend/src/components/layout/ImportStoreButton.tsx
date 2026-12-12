import { type ChangeEvent, useRef, useState } from 'react';
import { useApp } from '../../app/AppContext';
import { importStore, isDesktop } from '../../app/backend';
import { parseStoreSnapshot } from '../../app/storeTransfer';
import { icons } from '../ui/Icons';
import { KButton, type KButtonVariant } from '../ui/Primitives';

export function ImportStoreButton({
  variant = 'secondary',
  size = 'md',
}: {
  variant?: KButtonVariant;
  size?: 'sm' | 'md';
}) {
  const { dispatch } = useApp();
  const inputRef = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);

  const handleFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;

    setBusy(true);
    try {
      const text = await file.text();
      const snapshot = isDesktop()
        ? await importStore(text)
        : parseStoreSnapshot(text);
      if (!snapshot) throw new Error('无法读取密钥库文件');

      dispatch({ type: 'HYDRATE', snapshot });
      dispatch({
        type: 'SHOW_TOAST',
        message: `密钥库已导入 · ${snapshot.keys.length} 枚密钥`,
        tone: 'jade',
      });
    } catch (error) {
      dispatch({
        type: 'SHOW_TOAST',
        message: `导入失败：${String(error)}`,
        tone: 'red',
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <input
        ref={inputRef}
        type="file"
        accept=".json,application/json"
        hidden
        onChange={(event) => void handleFile(event)}
      />
      <KButton
        variant={variant}
        size={size}
        disabled={busy}
        onClick={() => inputRef.current?.click()}
      >
        <icons.upload size={12} />
        导入密钥库
      </KButton>
    </>
  );
}
