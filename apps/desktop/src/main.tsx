import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { AchievementToastOverlay } from './components/AchievementToastOverlay';
import { I18nProvider } from './i18n';
import { ThemeProvider } from './theme';
import { initWebMockAdapter } from './webAdapter';
import './index.css';

const isAchievementToastView =
  new URLSearchParams(window.location.search).get('view') === 'achievement-toast';

// Initialize web mock adapter when running in standard browser
if (!isAchievementToastView) {
  initWebMockAdapter();
}

ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
  isAchievementToastView ? (
    <AchievementToastOverlay />
  ) : (
    <React.StrictMode>
      <ThemeProvider>
        <I18nProvider>
          <App />
        </I18nProvider>
      </ThemeProvider>
    </React.StrictMode>
  ),
);
