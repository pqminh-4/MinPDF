import React from 'react';
import ReactDOM from 'react-dom/client';
import { App } from './App';
import './styles/index.css';

// Register 100% offline PWA Service Worker in production Web builds (skip inside Tauri desktop shell)
if (
  import.meta.env.PROD &&
  'serviceWorker' in navigator &&
  typeof (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ === 'undefined'
) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/sw.js').catch(() => {
      // Non-fatal in private browsing / file:// preview contexts
    });
  });
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
