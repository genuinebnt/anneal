import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Navigate, Outlet, RouterProvider, createRootRoute, createRoute, createRouter, useParams, useSearch } from "@tanstack/react-router";
import { DsaPage } from "./pages/DsaPage";
import { PatternIdea } from "./pages/PatternIdea";
import { PatternProblems } from "./pages/PatternProblems";
import { CalendarPage } from "./pages/CalendarPage";
import { DsaPlanPage } from "./pages/DsaPlanPage";
import { MockPage } from "./pages/MockPage";
import { DsaProblemPage } from "./pages/DsaProblemPage";
import { PatternPage } from "./pages/PatternPage";
import { ReviewPage } from "./pages/ReviewPage";
import { PracticePage } from "./pages/PracticePage";
import { LoginPage } from "./pages/LoginPage";
import { ProgressPage } from "./pages/ProgressPage";
import { SectionPage } from "./pages/SectionPage";
import { SeriesListPage, SeriesPage } from "./pages/SeriesPage";
import { TrackPage } from "./pages/TrackPage";
import { COURSE_ID, CoursePage } from "./pages/CoursePage";
import { CourseStagePage } from "./pages/CourseStagePage";
import { CourseConceptPage } from "./pages/CourseConceptPage";
import { Workspace } from "./workspace/Workspace";
import { installPressEffects } from "./components/kit";
import { KitPage } from "./pages/KitPage";
import { ToastHost } from "./components/toasts";
import { hydratePrefs } from "./prefs";
import { applyUi } from "./uiprefs";
import { ShortcutHelp } from "./components/ShortcutHelp";
import { Tips } from "./components/Tips";
import { WelcomeBack } from "./components/WelcomeBack";
import { ConnectionBanner } from "./components/ConnectionBanner";
import { ErrorScreen, NotFound } from "./components/ErrorScreen";
import { SettingsPage } from "./pages/SettingsPage";
import { AnalyticsPage } from "./pages/AnalyticsPage";
import { GraphPage } from "./pages/GraphPage";
import { LogPage } from "./pages/LogPage";
import { CompanyPage } from "./pages/CompanyPage";
import { SdHome } from "./pages/sd/SdHome";
import { CookbookHome } from "./pages/cookbook/CookbookHome";
import { CookbookRead } from "./pages/cookbook/CookbookRead";
import { CookbookSubject } from "./pages/cookbook/CookbookSubject";
import { ReadPage } from "./pages/ReadPage";
import { SdConceptPage, SdLearn } from "./pages/sd/SdLearn";
import { SdPlans } from "./pages/sd/SdPlans";
import { SdProblems } from "./pages/sd/SdProblems";
import { SdPractice } from "./pages/sd/SdPractice";
import { SdReview } from "./pages/sd/SdReview";
import { VimHome } from "./pages/vim/VimHome";
import { VimTrack } from "./pages/vim/VimTrack";
import { VimDrill } from "./pages/vim/VimDrill";
import { VimPractice } from "./pages/vim/VimPractice";
import { VimStats } from "./pages/vim/VimStats";
import { VimSpeed } from "./pages/vim/VimSpeed";
import { SecurityMap } from "./pages/security/SecurityMap";
import { SecurityPath } from "./pages/security/SecurityPath";
import { SecuritySkills } from "./pages/security/SecuritySkills";
import { SecuritySkill } from "./pages/security/SecuritySkill";
import { SecurityTracks } from "./pages/security/SecurityTracks";
import { SecurityTrack } from "./pages/security/SecurityTrack";
import { SecurityRole } from "./pages/security/SecurityRole";
import { SecurityChallenges } from "./pages/security/SecurityChallenges";
import { SecurityStep } from "./pages/security/SecurityStep";
import { SecurityLessons } from "./pages/security/SecurityLessons";
import { SecurityLesson } from "./pages/security/SecurityLesson";
import { stepQuery } from "./security/data";
import { readFilters, writeFilters } from "./security/model";
import "./styles/design.css";
import "./styles/app.css";
import "./styles/catalog.css";
import "./styles/progress.css";
import "./styles/dsa.css";
import "./styles/mock.css";
import "./styles/lessons.css";
import "./styles/review.css";
import "./styles/problem.css";
import "./styles/calendar.css";
import "./styles/kit.css";
import "./styles/course.css";
import "./styles/mock-course.css";
import "./styles/mock-section.css";
import "./styles/mock-extra.css";
import "./styles/polish.css";
import "./styles/focus-timer.css";
import "./styles/settings.css";
import "./styles/ui.css";
import "./styles/idea.css";
import "./styles/learn.css";
import "./styles/loops.css";
import "./styles/coursemap.css";
import "./styles/streaks.css";
import "./styles/patterncards.css";
import "./styles/frame.css";
import "./styles/layout.css";
import "./styles/mockint.css";
import "./styles/analytics.css";
import "./styles/graph.css";
import "./styles/palette.css";
import "./styles/sd.css";
import "./styles/plan.css";
import "./styles/rust.css";
// after the page styles it finishes
import "./styles/restyle.css";
import "./styles/sd-reading.css";
import "./styles/restyle-dsa.css";
import "./styles/rs-pages.css";
import "./styles/vim.css";
import "./styles/security.css";
import "./styles/security-tracks.css";

const rootRoute = createRootRoute({
  component: () => (
    <>
      <Outlet />
      <ToastHost />
      <ShortcutHelp />
      <WelcomeBack />
      <Tips />
      <ConnectionBanner />
    </>
  ),
});

const routes = [
  // Today is designed but needs the review queue (a later phase); start on DSA until then.
  createRoute({ getParentRoute: () => rootRoute, path: "/", component: () => <Navigate to="/dsa" /> }),
  createRoute({ getParentRoute: () => rootRoute, path: "/login", component: LoginPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa", component: DsaPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/plan", component: DsaPlanPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/calendar", component: CalendarPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/mock", component: MockPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/review", component: ReviewPage }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/dsa/patterns/$code",
    component: function Patterns() {
      const { code } = patternsRoute.useParams();
      return <PatternPage code={code} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/dsa/practice/$code",
    component: function Practice() {
      const { code } = practiceRoute.useParams();
      return <PracticePage code={code} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/d/$slug",
    component: function DsaProblem() {
      const { slug } = dsaProblemRoute.useParams();
      return <DsaProblemPage key={slug} slug={slug} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/rust", component: () => <SectionPage area="rust" /> }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/t/$track",
    component: function Track() {
      const { track } = trackRoute.useParams();
      return <TrackPage slug={track} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/p/$id",
    // `?series=` is the series the reader came from: it survives a reload and Back (docs/SERIES.md)
    validateSearch: (search: Record<string, unknown>): { series?: string } => (typeof search.series === "string" ? { series: search.series } : {}),
    component: function Problem() {
      const { id } = problemRoute.useParams();
      const { series } = problemRoute.useSearch();
      return <Workspace id={id} from={series} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/progress", component: ProgressPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/courses", component: () => <CoursePage course={COURSE_ID} /> }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/courses/$course",
    component: function CourseRoute() {
      const { course } = courseRoute.useParams();
      return <CoursePage course={course} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/courses/$course/$stage",
    component: function CourseStageRoute() {
      const { course, stage } = courseStageRoute.useParams();
      return <CourseStagePage key={stage} course={course} stage={stage} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/courses/$course/concept/$id",
    component: function CourseConceptRoute() {
      const { course, id } = courseConceptRoute.useParams();
      return <CourseConceptPage key={id} course={course} id={id} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/dsa/patterns/$code/problems",
    component: function PatternProblemsRoute() {
      const { code } = patternProblemsRoute.useParams();
      return <PatternProblems code={code} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/kit", component: KitPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/settings", component: SettingsPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/log", component: LogPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/company", component: CompanyPage }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/dsa/patterns/$code/idea",
    component: function PatternIdeaRoute() {
      const { code } = patternIdeaRoute.useParams();
      return <PatternIdea code={code} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/analytics", component: AnalyticsPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/graph", component: GraphPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/sd", component: SdHome }),
  createRoute({ getParentRoute: () => rootRoute, path: "/sd/learn", component: SdLearn }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/sd/learn/$id",
    component: function SdConceptRoute() {
      const { id } = sdConceptRoute.useParams();
      return <SdConceptPage key={id} id={id} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/sd/problems", component: SdProblems }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/sd/practice/$id",
    component: function SdPracticeRoute() {
      const { id } = sdPracticeRoute.useParams();
      return <SdPractice key={id} id={id} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/sd/review", component: SdReview }),
  createRoute({ getParentRoute: () => rootRoute, path: "/dsa/read", component: ReadPage }),
  createRoute({ getParentRoute: () => rootRoute, path: "/sd/plans", component: SdPlans }),
  createRoute({ getParentRoute: () => rootRoute, path: "/cookbook", component: CookbookHome }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/cookbook/$subject",
    component: function CookbookSubjectRoute() {
      const { subject } = useParams({ strict: false }) as { subject: string };
      return <CookbookSubject key={subject} id={subject} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/cookbook/p/$id",
    component: function CookbookPageRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <CookbookRead id={id} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/rust/series/$id",
    component: function SeriesRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SeriesPage key={id} id={id} />;
    },
  }),
  // added last: the routes above are picked out by their position
  createRoute({ getParentRoute: () => rootRoute, path: "/rust/series", component: SeriesListPage }),
  // the Vim tutor (pages/vim); a lesson's page is focus mode, with no app header
  createRoute({ getParentRoute: () => rootRoute, path: "/vim", component: VimHome }),
  createRoute({ getParentRoute: () => rootRoute, path: "/vim/stats", component: VimStats }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/vim/practice",
    validateSearch: (search: Record<string, unknown>): { review?: boolean; keys?: string[] } => ({
      ...(search.review === true || search.review === "true" ? { review: true } : {}),
      ...(Array.isArray(search.keys) ? { keys: search.keys.filter((k): k is string => typeof k === "string") } : {}),
    }),
    component: function VimPracticeRoute() {
      const { review, keys } = useSearch({ strict: false }) as { review?: boolean; keys?: string[] };
      return <VimPractice review={!!review} keys={keys} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/vim/$track",
    validateSearch: (search: Record<string, unknown>): { s?: string } => (typeof search.s === "string" ? { s: search.s } : {}),
    component: function VimTrackRoute() {
      const { track } = useParams({ strict: false }) as { track: string };
      const { s } = useSearch({ strict: false }) as { s?: string };
      return <VimTrack key={track} track={track} section={s} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/vim/$track/$lesson",
    component: function VimDrillRoute() {
      const { track, lesson } = useParams({ strict: false }) as { track: string; lesson: string };
      return <VimDrill key={`${track}/${lesson}`} track={track} lesson={lesson} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/vim/speed", component: VimSpeed }),
  // the Security section (pages/security); `topic` and `level` are where a link means to land, the filters of the list live in its address
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security",
    validateSearch: (search: Record<string, unknown>): { topic?: number } => ({ topic: readFilters({ topic: search.topic }).topic }),
    component: SecurityMap,
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/path",
    validateSearch: (search: Record<string, unknown>): { level?: number; step?: string } => {
      const level = Number(search.level);
      return level >= 1 && level <= 8 && Number.isInteger(level) ? { level, ...(typeof search.step === "string" ? { step: search.step } : {}) } : {};
    },
    component: SecurityPath,
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/skills",
    validateSearch: (search: Record<string, unknown>): { topic?: number; now?: true } => ({ topic: readFilters({ topic: search.topic }).topic, now: search.now ? true : undefined }),
    component: SecuritySkills,
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/skills/$id",
    validateSearch: (search: Record<string, unknown>): { show?: "must" | "all" } => (search.show === "must" || search.show === "all" ? { show: search.show } : {}),
    component: function SecuritySkillRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SecuritySkill key={id} id={id} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/security/tracks", component: SecurityTracks }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/tracks/$id",
    validateSearch: (search: Record<string, unknown>): { stage?: number; step?: string } => {
      const stage = Number(search.stage);
      return { ...(stage >= 1 && Number.isInteger(stage) ? { stage } : {}), ...(typeof search.step === "string" ? { step: search.step } : {}) };
    },
    component: function SecurityTrackRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SecurityTrack key={id} id={id} />;
    },
  }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/roles/$id",
    validateSearch: (search: Record<string, unknown>): { stage?: number; step?: string; show?: "core" } => {
      const stage = Number(search.stage);
      return { ...(stage >= 1 && Number.isInteger(stage) ? { stage } : {}), ...(typeof search.step === "string" ? { step: search.step } : {}), ...(search.show === "core" ? { show: "core" } : {}) };
    },
    component: function SecurityRoleRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SecurityRole key={id} id={id} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/security/challenges", validateSearch: (search: Record<string, unknown>) => writeFilters(readFilters(search)), component: SecurityChallenges }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/c/$id",
    // asked for as soon as a link to it is pointed at or touched
    loader: ({ params }) => void queryClient.prefetchQuery(stepQuery(params.id)),
    component: function SecurityStepRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SecurityStep id={id} />;
    },
  }),
  createRoute({ getParentRoute: () => rootRoute, path: "/security/lessons", component: SecurityLessons }),
  createRoute({
    getParentRoute: () => rootRoute,
    path: "/security/lessons/$id",
    // the heading to open it at, counted from 0
    validateSearch: (search: Record<string, unknown>): { part?: number } => (Number.isInteger(search.part) ? { part: search.part as number } : {}),
    component: function SecurityLessonRoute() {
      const { id } = useParams({ strict: false }) as { id: string };
      return <SecurityLesson id={id} />;
    },
  }),
] as const;
const patternsRoute = routes[7];
const practiceRoute = routes[8];
const dsaProblemRoute = routes[9];
const trackRoute = routes[11];
const problemRoute = routes[12];
const courseRoute = routes[15];
const courseStageRoute = routes[16];
const courseConceptRoute = routes[17];
const patternProblemsRoute = routes[18];
const patternIdeaRoute = routes[23];
const sdConceptRoute = routes[28];
const sdPracticeRoute = routes[30];

// Pages are preloaded when their link is hovered, scroll positions come back with Back, and a page that throws shows a way out instead of a blank screen.
const router = createRouter({ routeTree: rootRoute.addChildren([...routes]), defaultPreload: "intent", defaultPreloadStaleTime: 30_000, scrollRestoration: true, scrollRestorationBehavior: "instant", defaultErrorComponent: ErrorScreen, defaultNotFoundComponent: NotFound });

declare module "@tanstack/react-router" {
  interface Register {
    router: typeof router;
  }
}

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 5_000, refetchOnWindowFocus: false } },
});

installPressEffects();
void hydratePrefs().then(() => {
  applyUi();
  return createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </StrictMode>,
  );
});
