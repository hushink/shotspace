import { CustomerDetailPage } from '../features/customers/CustomerDetailPage';
import { CustomerFormPage } from '../features/customers/CustomerFormPage';
import { CustomersPage } from '../features/customers/CustomersPage';
import { GeneratePage } from '../features/generate/GeneratePage';
import { KeyDetailPage } from '../features/keys/KeyDetailPage';
import { KeysPage } from '../features/keys/KeysPage';
import { OverviewPage } from '../features/overview/OverviewPage';
import { useApp } from './AppContext';

export function KeygenRouter() {
  const { state } = useApp();

  switch (state.route) {
    case 'generate':
      return <GeneratePage />;
    case 'keys':
      return <KeysPage />;
    case 'keyDetail':
      return <KeyDetailPage />;
    case 'customers':
      return <CustomersPage />;
    case 'customerNew':
      return <CustomerFormPage editing={false} />;
    case 'customerEdit':
      return <CustomerFormPage editing />;
    case 'customerDetail':
      return <CustomerDetailPage />;
    default:
      return <OverviewPage />;
  }
}
