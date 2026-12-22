import { invoke } from '@tauri-apps/api/core';
import type {
  MapTemplate,
  Plan,
  PlanLibrary,
  PlayerAnchorResult,
  RawRecognition,
  RecognitionConfig,
  RecognitionItemId,
  RecognitionRoiRequest,
  RecognitionTestResult,
  Rect,
  RotationStrategy,
  Route,
  Stage,
  Step,
  StepCoordinateResult,
  TemplateImageInfo,
  TemplateMatch,
  TemplateMatchTestResult,
  WindowBinding,
  WindowScanResult,
  WindowTarget,
} from './planTypes';

export const planApi = {
  loadLibrary: () =>
    invoke<PlanLibrary>('load_plan_library').then((result) => result.plans),
  loadPlan: (id: string) => invoke<Plan | null>('load_plan', { id }),
  createPlan: (id: string, name: string, templateIds: string[] = []) =>
    invoke<Plan>('create_plan', { id, name, templateIds }),
  savePlan: (plan: Plan) => invoke<Plan>('save_plan', { plan }),
  deletePlan: (id: string) => invoke<boolean>('delete_plan', { id }),
  updatePlanMeta: (id: string, name: string, enabled: boolean) =>
    invoke<void>('update_plan_meta', { id, name, enabled }),
  saveWindowBinding: (id: string, binding: WindowBinding) =>
    invoke<void>('save_window_binding', { id, binding }),
  scanWindows: (id: string, windowBinding?: WindowBinding) =>
    invoke<WindowScanResult>('scan_plan_windows', { id, windowBinding }),
  focusMatchedWindow: (id: string, windowBinding?: WindowBinding) =>
    invoke<WindowTarget | null>('focus_matched_window', { id, windowBinding }),
  readPlayerAnchor: (id: string, templateId: string) =>
    invoke<PlayerAnchorResult>('read_player_anchor', { id, templateId }),
  resolveStepCoordinate: (
    id: string,
    templateId: string,
    xRatio: number,
    yRatio: number,
  ) =>
    invoke<StepCoordinateResult>('resolve_step_coordinate', {
      id,
      templateId,
      xRatio,
      yRatio,
    }),
  ocrRegion: (id: string, roi: Rect, windowBinding?: WindowBinding) =>
    invoke<string>('ocr_region', { id, roi, windowBinding }),
  recognizeTemplateRois: (
    id: string,
    templateId: string,
    items: RecognitionItemId[],
    rois?: RecognitionRoiRequest[],
    windowBinding?: WindowBinding,
  ) =>
    invoke<Record<string, RawRecognition>>('recognize_template_rois', {
      id,
      templateId,
      items,
      rois,
      windowBinding,
    }),
  evaluateRecognition: (config: RecognitionConfig, text: string) =>
    invoke<RecognitionTestResult>('evaluate_recognition', { config, text }),
  saveRotation: (id: string, rotation: RotationStrategy) =>
    invoke<void>('save_rotation', { id, rotation }),
  saveTemplate: (id: string, template: MapTemplate) =>
    invoke<void>('save_template', { id, template }),
  deleteTemplate: (id: string, templateId: string) =>
    invoke<void>('delete_template', { id, templateId }),
  loadGlobalTemplates: () => invoke<MapTemplate[]>('load_global_templates'),
  saveGlobalTemplate: (template: MapTemplate) =>
    invoke<void>('save_global_template', { template }),
  deleteGlobalTemplate: (templateId: string) =>
    invoke<void>('delete_global_template', { templateId }),
  setPlanTemplates: (id: string, templateIds: string[]) =>
    invoke<void>('set_plan_templates', { id, templateIds }),
  chooseTemplateImage: () =>
    invoke<TemplateImageInfo | null>('choose_template_image'),
  readTemplateImage: (name: string) =>
    invoke<number[]>('read_template_image', { name }),
  testTemplateMatch: (
    id: string,
    roi: Rect,
    method: TemplateMatch,
    windowBinding?: WindowBinding,
  ) =>
    invoke<TemplateMatchTestResult>('test_template_match', {
      id,
      roi,
      method,
      windowBinding,
    }),
  saveRoute: (id: string, route: Route) =>
    invoke<void>('save_route', { id, route }),
  deleteRoute: (id: string, routeId: string) =>
    invoke<void>('delete_route', { id, routeId }),
  saveStage: (id: string, routeId: string, stage: Stage) =>
    invoke<void>('save_stage', { id, routeId, stage }),
  deleteStage: (id: string, routeId: string, stageId: string) =>
    invoke<void>('delete_stage', { id, routeId, stageId }),
  saveStep: (id: string, routeId: string, stageId: string, step: Step) =>
    invoke<void>('save_step', { id, routeId, stageId, step }),
  deleteStep: (id: string, routeId: string, stageId: string, stepId: string) =>
    invoke<void>('delete_step', { id, routeId, stageId, stepId }),
};
