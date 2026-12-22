import { Flex } from '@chakra-ui/react';
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Navigate,
  Outlet,
  useNavigate,
  useParams,
  useRouterState,
} from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { ScenarioSelect } from '../components/layout/ScenarioSelect';
import { TopBar } from '../components/layout/TopBar';
import { AuthorizationPage } from '../features/authorization/AuthorizationPage';
import { RealAuthorizationPage } from '../features/authorization/RealAuthorizationPage';
import { BrandPage } from '../features/brand/BrandPage';
import { FeedbackPage } from '../features/feedback/FeedbackPage';
import { LicensePage } from '../features/license/LicensePage';
import { RealLicensePage } from '../features/license/RealLicensePage';
import { PlanPage } from '../features/plans/PlanPage';
import { GlobalTemplatesPage } from '../features/templates/TemplatesPage';
import {
  DownloadNotification,
  UpdateDialog,
} from '../features/update/UpdateDialog';
import { WorkbenchPage } from '../features/workbench/WorkbenchPage';
import { useAppState } from './appState';
import { scenarioPath } from './scenarios';
import { TrayBridge } from './TrayBridge';
import type { PlanSection, Scenario, WorkbenchMode } from './types';
import { isTauriWindow } from './windowControls';

const planSections: PlanSection[] = ['binding', 'routes', 'rules'];

function RootLayout() {
  const {
    activated,
    authorizationReady,
    licenseStatus,
    serviceRunning,
    toggleService,
    scenario,
    setScenario,
  } = useAppState();
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  const navigate = useNavigate();
  useEffect(() => {
    if (
      isTauriWindow() &&
      authorizationReady &&
      !activated &&
      !pathname.startsWith('/license') &&
      pathname !== '/' &&
      pathname !== '/brand'
    ) {
      void navigate({ to: '/license/lock', replace: true });
    }
  }, [activated, authorizationReady, navigate, pathname]);
  const licenseShell =
    pathname.startsWith('/license') ||
    (pathname === '/' && (!activated || licenseStatus?.mode === 'grace'));
  const standalone =
    pathname === '/feedback' || pathname === '/tray' || pathname === '/brand';
  const activeView = pathname.startsWith('/plans')
    ? 'plans'
    : pathname.startsWith('/templates')
      ? 'templates'
      : pathname.startsWith('/authorization')
        ? 'authorization'
        : 'workbench';

  const openScenario = (next: Scenario) => {
    setScenario(next);
    navigate({ to: scenarioPath(next, activated) });
  };

  return (
    <Flex
      width="100vw"
      height="100vh"
      minW="0"
      minH="0"
      direction="column"
      bg="ink"
      overflow="hidden"
      position="relative"
    >
      <TrayBridge />
      {!licenseShell && !standalone ? (
        <TopBar
          activeView={activeView}
          onNavigate={(view) => {
            setScenario('app');
            navigate({
              to:
                view === 'plans'
                  ? '/plans/01/binding'
                  : view === 'templates'
                    ? '/templates'
                    : view === 'authorization'
                      ? '/authorization'
                      : '/workbench',
            });
          }}
          serviceRunning={serviceRunning}
          onToggleService={() => {
            if (licenseStatus?.mode === 'grace') {
              void navigate({ to: '/license/grace' });
              return;
            }
            toggleService();
            if (!serviceRunning) {
              setScenario('app');
              navigate({ to: '/workbench' });
            }
          }}
          onScenarioChange={openScenario}
        />
      ) : null}
      <Flex
        as="main"
        aria-label="页面内容"
        flex="1"
        minH="0"
        minW="0"
        overflow="auto"
        tabIndex={0}
      >
        <Flex minW="0" minH="100%" height="100%" width="100%" flex="1">
          <Outlet />
        </Flex>
      </Flex>
      <ScenarioSelect value={scenario} onChange={openScenario} />
    </Flex>
  );
}

function LicenseRoute({ variant }: { variant: 'lock' | 'grace' | 'change' }) {
  const { activate, activated, licenseStatus } = useAppState();
  const navigate = useNavigate();
  if (isTauriWindow()) {
    return (
      <RealLicensePage
        status={licenseStatus}
        onActivate={async (serial) => {
          await activate(serial);
          await navigate({ to: '/workbench', replace: true });
        }}
        onBack={
          activated
            ? () => {
                void navigate({ to: '/workbench' });
              }
            : undefined
        }
      />
    );
  }
  return (
    <LicensePage
      variant={variant}
      onActivate={() => {
        void activate();
        navigate({ to: '/workbench', replace: true });
      }}
    />
  );
}

function IndexRoute() {
  const { activated, authorizationReady, licenseStatus } = useAppState();
  if (isTauriWindow() && !authorizationReady) {
    return (
      <Flex width="full" align="center" justify="center" color="textSub">
        正在读取授权状态…
      </Flex>
    );
  }
  if (isTauriWindow() && licenseStatus?.mode === 'grace') {
    return <LicenseRoute variant="grace" />;
  }
  if (activated) {
    return <Navigate to="/workbench" replace />;
  }
  return <LicenseRoute variant="lock" />;
}

function WorkbenchRoute({ mode }: { mode: WorkbenchMode }) {
  const { serviceRunning } = useAppState();
  return <WorkbenchPage serviceRunning={serviceRunning} mode={mode} />;
}

function PlanRoute() {
  const params = useParams({ strict: false }) as {
    planId?: string;
    section?: string;
  };
  const navigate = useNavigate();
  const planId = params.planId ?? '01';
  const section = planSections.includes(params.section as PlanSection)
    ? (params.section as PlanSection)
    : 'binding';
  return (
    <PlanPage
      planId={planId}
      section={section}
      onSectionChange={(next) => navigate({ to: `/plans/${planId}/${next}` })}
      onPlanSelect={(nextId, nextSection) =>
        navigate({ to: `/plans/${nextId}/${nextSection ?? section}` })
      }
    />
  );
}

function AuthorizationRoute() {
  const { licenseStatus } = useAppState();
  const navigate = useNavigate();
  if (isTauriWindow()) {
    return (
      <RealAuthorizationPage
        status={licenseStatus}
        onChangeKey={() => void navigate({ to: '/license/change' })}
      />
    );
  }
  return (
    <AuthorizationPage
      onChangeKey={() => navigate({ to: '/license/change' })}
    />
  );
}

function UpdateRoute() {
  const { serviceRunning } = useAppState();
  const navigate = useNavigate();
  const [stage, setStage] = useState<'dialog' | 'downloading'>('dialog');
  return (
    <>
      <WorkbenchPage serviceRunning={serviceRunning} mode="live" />
      <UpdateDialog
        open={stage === 'dialog'}
        onClose={() => navigate({ to: '/workbench' })}
        onUpdate={() => setStage('downloading')}
      />
      {stage === 'downloading' ? (
        <DownloadNotification onClose={() => navigate({ to: '/workbench' })} />
      ) : null}
    </>
  );
}

const rootRoute = createRootRoute({ component: RootLayout });

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/',
  component: IndexRoute,
});

const licenseLockRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/license/lock',
  component: () => <LicenseRoute variant="lock" />,
});

const licenseGraceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/license/grace',
  component: () => <LicenseRoute variant="grace" />,
});

const licenseChangeRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/license/change',
  component: () => <LicenseRoute variant="change" />,
});

const workbenchRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/workbench',
  component: () => <WorkbenchRoute mode="live" />,
});

const workbenchUnboundRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/workbench/unbound',
  component: () => <WorkbenchRoute mode="unbound" />,
});

const workbenchSettledRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/workbench/settled',
  component: () => <WorkbenchRoute mode="settled" />,
});

const workbenchRandomRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/workbench/random',
  component: () => <WorkbenchRoute mode="random" />,
});

const workbenchAiRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/workbench/ai',
  component: () => <WorkbenchRoute mode="ai" />,
});

const planRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/plans/$planId/$section',
  component: PlanRoute,
});

const templatesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/templates',
  component: GlobalTemplatesPage,
});

const authorizationRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/authorization',
  component: AuthorizationRoute,
});

const feedbackRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/feedback',
  component: FeedbackPage,
});

const brandRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/brand',
  component: BrandPage,
});

const updateRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/update',
  component: UpdateRoute,
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  licenseLockRoute,
  licenseGraceRoute,
  licenseChangeRoute,
  workbenchRoute,
  workbenchUnboundRoute,
  workbenchSettledRoute,
  workbenchRandomRoute,
  workbenchAiRoute,
  planRoute,
  templatesRoute,
  authorizationRoute,
  feedbackRoute,
  brandRoute,
  updateRoute,
]);

export function createAppRouter(initialPath = '/') {
  return createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [initialPath] }),
    defaultPreload: false,
  });
}
