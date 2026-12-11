import {createRoot} from 'react-dom/client';
import { isTauri } from '@tauri-apps/api/core';
import App from './App.tsx';
import './index.css';
import { registerServiceWorker } from './lib/pwa';
import 'virtual:legos-design-system.css';

if (isTauri() && /Mac/.test(navigator.platform)) document.documentElement.classList.add('mac-app');

createRoot(document.getElementById('root')!).render(<App />);

registerServiceWorker();
