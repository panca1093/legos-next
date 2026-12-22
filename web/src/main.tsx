import {createRoot} from 'react-dom/client';
import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import App from './App.tsx';
import './index.css';
import { registerServiceWorker } from './lib/pwa';
import 'virtual:legos-design-system.css';

if (isTauri() && /Mac/.test(navigator.platform)) {
  document.documentElement.classList.add('mac-app');
  const win = getCurrentWindow();
  const syncFullscreen = () => void win.isFullscreen().then((full) => document.documentElement.classList.toggle('mac-fullscreen', full));
  void win.onResized(syncFullscreen);
  syncFullscreen();
} else if (!isTauri()) {
  document.documentElement.classList.add('mac-app', 'mac-fullscreen');
}

createRoot(document.getElementById('root')!).render(<App />);

registerServiceWorker();
