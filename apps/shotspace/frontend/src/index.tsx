import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './theme/fonts.css';

const appParams = new URLSearchParams(window.location.search);
const trayWindow =
  (window as { __SHOTSPACE_TRAY__?: boolean }).__SHOTSPACE_TRAY__ === true;
if (
  trayWindow ||
  appParams.get('roi') === '1' ||
  appParams.get('coordinate') === '1'
) {
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
}

const rootEl = document.getElementById('root');
if (rootEl) {
  const root = createRoot(rootEl);
  root.render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
