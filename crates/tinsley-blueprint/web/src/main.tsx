import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './fonts.css';
import './styles.css';
import './styles-catalog.css';
import './styles-workflows.css';
import './styles-ops.css';
import './styles-records.css';
import './styles-workshop.css';
import './styles-workshop-catalog.css';
import './styles-workshop-players.css';
import './styles-workshop-sparrow.css';
import './styles-workshop-rewards.css';
import './styles-workshop-quests.css';
import './styles-workshop-ops.css';
import './styles-workshop-records.css';
import './styles-workshop-admin.css';
import './styles-workshop-hardening.css';
import './styles-tokens.css';
import './styles-canonical.css';

const container = document.getElementById('root');
if (!container) {
  throw new Error('BLUEPRINT root element is missing from index.html');
}

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
