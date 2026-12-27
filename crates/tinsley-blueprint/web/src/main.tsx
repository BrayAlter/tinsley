import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import './fonts.css';
import './styles.css';
import './styles-catalog.css';
import './styles-workflows.css';
import './styles-ops.css';
import './styles-records.css';

const container = document.getElementById('root');
if (!container) {
  throw new Error('BLUEPRINT root element is missing from index.html');
}

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
