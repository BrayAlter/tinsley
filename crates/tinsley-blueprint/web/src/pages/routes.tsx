import type { Route } from '../router';
import { OverviewPage } from './Overview';
import { PlayersPage } from './Players';
import { CatalogPage } from './Catalog';
import { SparrowPage } from './Sparrow';
import { WelcomeMailPage } from './WelcomeMail';
import { RewardsPage } from './Rewards';
import { QuestsPage } from './Quests';
import { ClockworkPage } from './Clockwork';
import { ArchivePage } from './Archive';
import { FoundryPage } from './Foundry';
import { ServicesPage } from './Services';
import { AuditPage } from './Audit';
import { SettingsPage } from './Settings';

export function PageRouter({ route }: { route: Route }) {
  switch (route.page) {
    case 'overview':
      return <OverviewPage />;
    case 'players':
      return <PlayersPage route={route} />;
    case 'catalog':
      return <CatalogPage route={route} />;
    case 'sparrow':
      return route.path[0] === 'welcome' ? <WelcomeMailPage /> : <SparrowPage route={route} />;
    case 'quests':
      return <QuestsPage route={route} />;
    case 'rewards':
      return <RewardsPage route={route} />;
    case 'clockwork':
      return <ClockworkPage />;
    case 'archive':
      return <ArchivePage />;
    case 'foundry':
      return <FoundryPage />;
    case 'services':
      return <ServicesPage />;
    case 'audit':
      return <AuditPage />;
    case 'settings':
      return <SettingsPage />;
    default:
      return <OverviewPage />;
  }
}
