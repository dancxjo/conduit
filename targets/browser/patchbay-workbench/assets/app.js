import { decorate } from "/assets/gui-icons.mjs";
import { joinBrowserBody } from "/assets/browser-membership.js";
import { createApplicationFaceHost } from "/assets/application-face.mjs";
import { arrangeFlow, configureFlowStorage, configureFlowWorkspaceValidator, fitFlow, flowStorageSettled, flowViewport, focusFlow, panFlow, renderFlow, zoomFlow } from "/assets/flow.js";
import { installPlotWorkbench, selectionFacts, selectionTitle } from "/assets/plot-workbench.js";
import { ConfigurationValueError, authoringBasis, requireAuthoringSuccess, snapshotOrder, renderConfigurationFields as renderFieldControls } from "/assets/authoring.js";
import { installWorkspaceControls } from "/assets/workspace-controls.js";
import { lensForCursor, projectCurrent } from "/assets/portable-navigation.js";
import { createPatchbaySharedFace } from "/assets/shared-face.js";
import { createProductMasthead } from "/assets/product-masthead.mjs";
import { BrowserWebSocketLine } from "/assets/websocket-line.mjs";
import { BrowserFaceClient } from "/assets/browser-sdk-face.mjs";
import { instantiateTextLabLive, runTextLabLive } from "/assets/text-lab-live-runtime.mjs";

const schema = "conduit.patchbay.portable-face";
const membershipStorageSchema = "conduit.patchbay/browser-membership@1";
const membershipStorageKey = "body-membership";
const state = { palettePlacement:null, snapshot:null, projected:null, selected:null, selectedPart:null, selectedCandidate:null, formQuery:"", gearQuery:"", authoringValues:new Map(), cordSource:null, rerouteCord:null, lens:"world", inspectorOpen:false, inspectorDepth:false, inspectorTransition:null, savedEvidenceBody:null, savedEvidenceRevision:null, bodyInvitation:null, retainedMembershipCredential:null, bodyMembershipInterrupted:false, bodyMembershipReturningFreshBoot:false, bodyMembershipEvidenceAdoption:Promise.resolve() };
const apiUrl=path=>new URL(`api/${path}`,document.baseURI).href;
// The renderer's finite snapshot contract permits up to 1,703,936 bytes.
// Keep this client ceiling above that bound while retaining a finite SDK limit.
const face = new BrowserFaceClient({ maximumResponseBytes: 2 * 1024 * 1024 });
const applicationFace = createApplicationFaceHost();
const sharedFace = createPatchbaySharedFace(applicationFace);
const productMasthead = createProductMasthead(applicationFace, "product-masthead", "patchbay");
const presentDefinitions = sharedFace.definitions;
const presentActions = sharedFace.actions;
const presentSharedStatus = sharedFace.status;
const faceTextEncoder = new TextEncoder();
let admittedRuntimeBytes = null;
let makerWorkbench = null;
let admittedApplicationStorage = null;
function presentStatus(text, component = "status") {
  productMasthead.present(text, component);
  makerWorkbench?.notice(text, component);
}

function renderConfigurationFields(root, fields, apply, options = {}) {
  return renderFieldControls(root, fields, apply, { ...options,
    decorateButton: button => decorate(button, "Confirm"),
  });
}

function boundedFaceText(value, maximumBytes = 256) {
  if (faceTextEncoder.encode(value).byteLength <= maximumBytes) return value;
  let result = "", retainedBytes = 0;
  for (const character of value) {
    const characterBytes = faceTextEncoder.encode(character).byteLength;
    if (retainedBytes + characterBytes + 3 > maximumBytes) break;
    result += character;
    retainedBytes += characterBytes;
  }
  return `${result}…`;
}

function requireSnapshot(value) {
  const face=value?.face;
  if (!value || value.schema!==schema || !Number.isSafeInteger(value.revision) || value.revision!==face?.revision) throw new Error("unsupported snapshot schema");
  if (!face.basis || typeof face.identity!=="string" || !Array.isArray(face.subjects) || !Array.isArray(face.relationships) || !Array.isArray(face.properties) || !Array.isArray(face.text) || !Array.isArray(face.actions) || !Array.isArray(face.disclosures) || !Array.isArray(value.temporal_context) || !value.renderer?.plan || !value.renderer?.manifestation || value.entrance?.body_id!==face.basis.body_id || value.entrance?.face_id!==face.identity) throw new Error("malformed portable renderer execution");
  for(const fact of value.temporal_context){if(typeof fact.relative_time!=="string"||typeof fact.role!=="string"||typeof fact.subject!=="string"||typeof fact.reference?.identity!=="string"||typeof fact.reference?.instant?.clock_basis!=="string"||typeof fact.source?.clock_basis!=="string"||!face.subjects.some(subject=>subject.identity===fact.subject))throw new Error("malformed temporal context");}
  for(const action of face.actions){if(typeof action.identity!=="string"||typeof action.target!=="string"||typeof action.name!=="string"||!(action.availability==="Available"||action.availability?.Unavailable||action.availability?.Refused))throw new Error("malformed semantic action");}
  if(value.parts&&(!Array.isArray(value.parts.parts)||!Array.isArray(value.parts.wants_to_join)||!Array.isArray(value.parts.actions)||value.parts.body_id!==face.basis.body_id||!value.parts.truth_explanation||Object.values(value.parts.truth_explanation).some(explanation=>typeof explanation!=="string")))throw new Error("malformed canonical Parts projection");
  if(value.authoring&&(!Array.isArray(value.authoring.palette)||value.authoring.palette.length>128||typeof value.authoring.source_document_id!=="string"||typeof value.authoring.expanded_plot_id!=="string"||!Number.isSafeInteger(value.authoring.source_revision)))throw new Error("malformed bounded authoring projection");
  if(value.body_workbench&&(!Array.isArray(value.body_workbench.reviewed_plots)||value.body_workbench.reviewed_plots.length>16||value.body_workbench.reviewed_plots.some(plot=>typeof plot.label!=="string"||typeof plot.source_document_id!=="string"||typeof plot.checked_plot_id!=="string")))throw new Error("malformed bounded Body Plot inventory");
  if(value.body_host_offer_evidence&&(!Array.isArray(value.body_host_offer_evidence.capability_summary)||value.body_host_offer_evidence.capability_summary.length>16||value.body_host_offer_evidence.stage!=="AdmittedMembership"||value.body_host_offer_evidence.proof_class!=="SelfReported"||!Number.isSafeInteger(value.body_host_offer_evidence.freshness_sequence)||value.body_host_offer_evidence.freshness_sequence<1))throw new Error("malformed bounded Body Host offer evidence");
  if(value.body_host_planning_offer&&(!Array.isArray(value.body_host_planning_offer.capabilities)||value.body_host_planning_offer.capabilities.length<1||value.body_host_planning_offer.capabilities.length>16||value.body_host_planning_offer.stage!=="Planning"||value.body_host_planning_offer.proof_class!=="SelfReported"||!Number.isSafeInteger(value.body_host_planning_offer.freshness_sequence)||value.body_host_planning_offer.freshness_sequence<1))throw new Error("malformed policy-admitted body Host planning offer");
  if(value.watches&&(!Array.isArray(value.watches.eligible_subjects)||!Array.isArray(value.watches.watches)||value.watches.watches.length>8||!Number.isSafeInteger(value.watches.revision)))throw new Error("malformed bounded debugger Watches");
  if(value.watches?.watches.some(watch=>!Array.isArray(watch.learned_projections??[])||(watch.learned_projections??[]).length>8||(watch.learned_projections??[]).some(projection=>!Number.isSafeInteger(projection.observation_sequence)||projection.max_updates_per_second<1||projection.projection==="signal"&&(!Array.isArray(projection.detail?.points)||projection.detail.points.length>96)||projection.projection==="tensor"&&(!Array.isArray(projection.detail?.bounded_slice_milli)||projection.detail.bounded_slice_milli.length>32)||projection.projection==="probabilistic"&&(!Array.isArray(projection.detail?.alternatives)||projection.detail.alternatives.length>8)||projection.projection==="training"&&(!Array.isArray(projection.detail?.objectives)||projection.detail.objectives.length>8))))throw new Error("malformed bounded learned Watch projection");
  if((value.timeline&&!value.timeline_projection)||(!value.timeline&&value.timeline_projection)||value.timeline&&(!Array.isArray(value.timeline.events)||value.timeline.events.length>128||value.timeline.retained_bytes>65536||!Number.isSafeInteger(value.timeline.revision)||!Array.isArray(value.timeline_projection.states)||!Array.isArray(value.timeline_projection.watch_states)))throw new Error("malformed bounded debugger timeline");
  if(value.debugger_control&&(!Array.isArray(value.debugger_control.eligible_subjects)||value.debugger_control.eligible_subjects.length>16||!Number.isSafeInteger(value.debugger_control.revision)))throw new Error("malformed bounded debugger execution control");
  for (const property of face.properties) {
    const base=property.value?.BaseImplementationId;
    if (base!==undefined && (typeof base!=="string" || base.length===0)) throw new Error("malformed Base implementation identity");
  }
  projectCurrent(value);
  return value;
}

function summaryText(value){const full=propertyText(value);return value.Identity!==undefined&&full.length>38?`${full.slice(0,24)}…${full.slice(-8)}`:full;}
function subjects(role){return state.snapshot.face.subjects.filter(subject=>!role||subject.role===role);}
function projectedSubjects(role){return state.projected.subjects.filter(subject=>!role||subject.role===role);}
function texts(identity){return state.snapshot.face.text.filter(item=>item.subject===identity).map(item=>item.text);}
function properties(identity){return state.snapshot.face.properties.filter(item=>item.subject===identity);}
function projectedProperties(identity){return state.projected.properties.filter(item=>item.subject===identity);}
function property(identity,name){return properties(identity).find(item=>item.name===name);}
function semanticActions(identity){return state.projected.actions.filter(action=>action.target===identity);}
function currentFaceBasis(){return {face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision};}
function semanticIdentity(subject){return property(subject,"semantic-id")?.value?.Identity??null;}
async function authoringEdit(operation,primary,extra={}){const a=state.snapshot.authoring;if(!a)throw new Error("canonical authoring is unavailable");return requireAuthoringSuccess(await dispatchInteraction({kind:"edit",edit:{source_document_id:a.source_document_id,source_revision:a.source_revision,expanded_plot_id:a.expanded_plot_id,operation,primary,...extra}}));}
function actionAvailability(action){
  if(action.availability==="Available")return {available:true,state:"Available",explanation:null};
  if(action.availability?.Unavailable)return {available:false,state:"Unavailable",explanation:action.availability.Unavailable.explanation};
  if(action.availability?.Refused)return {available:false,state:"Refused",explanation:action.availability.Refused.explanation};
  throw new Error("unsupported semantic action availability");
}
function renderSemanticActions(identity){
  const desired=semanticActions(identity);
  sharedFace.present("semantic-actions",{
    actions:desired.map((_,index)=>({id:`semantic-${index}`,event:"activate"})),
    nodes:[
      {parent:null,component:"action-group",key:"semantic-actions",text:"Selected subject actions",action:null},
      ...desired.flatMap((action,index)=>{const availability=actionAvailability(action);return [
        {parent:0,component:"button",key:`semantic-${index}`,text:action.name.toUpperCase(),state:availability.available?"ready":"unavailable",action:availability.available?index:null},
        {parent:0,component:availability.state==="Refused"?"refused-evidence":availability.state==="Unavailable"?"missing-evidence":"status",key:`availability-${index}`,text:availability.explanation?`${availability.state}: ${availability.explanation}`:availability.state,action:null},
      ];}),
    ],
  },{onEvent(event){const index=Number(event.action.slice("semantic-".length));dispatchSemanticAction(desired[index]);}});
}
function propertyText(value){
  if(value.Identity!==undefined)return value.Identity;
  if(value.Text!==undefined)return value.Text;
  if(value.Count!==undefined)return String(value.Count);
  if(value.Flag!==undefined)return String(value.Flag);
  if(value.BaseImplementationId!==undefined)return value.BaseImplementationId;
  if(value.ValueContract!==undefined)return JSON.stringify(value.ValueContract);
  return "unsupported";
}

function displaySelection(identity){
  state.selected=identity;
  document.querySelectorAll("[data-subject]").forEach(item=>{const selected=item.dataset.subject===identity;item.classList.toggle("selected",selected);if(item instanceof HTMLInputElement&&item.type==="radio")item.checked=selected;});
  const subject=state.projected.subjects.find(item=>item.identity===identity);
  document.body.dataset.inspectorOpen=String(state.inspectorOpen);
  document.querySelector("#toggle-inspector").setAttribute("aria-expanded",String(state.inspectorOpen));
  const summary=document.querySelector("#inspector .selected-summary"),exact=document.querySelector("#inspector .exact-selection");
  document.querySelector("#clear-selection").hidden=!subject;
  document.querySelector("#center-flow").disabled=!subject;
  if(!subject){presentDefinitions("selection-summary",[]);presentDefinitions("selection-exact",[]);renderSemanticActions(null);renderAuthoringActions(null);renderTimeline(null);renderWatches(null);exact.hidden=true;document.querySelector("#inspector .inspector-hint").textContent="Select a host, Body, Plot, Gear, Port, or Cord. Selection owns detail.";return;}
  const depth=state.projected.cursor?.depth??"Exact";exact.hidden=!(["Detail","Exact"].includes(depth));document.querySelector("#inspector .inspector-hint").textContent=selectionTitle(state.snapshot,subject);
  const selectedProperties=projectedProperties(identity),visible=selectedProperties.filter(item=>lensProperty(state.lens,item.name)),summaryFacts=selectionFacts(state.snapshot,subject)??[["Meaning",subject.name],["Subject",subject.role],...visible.map(item=>[item.name.startsWith("authored-control-")?"Authored configuration":item.name,summaryText(item.value)])];
  if(state.lens==="signs"){const signs=selectedProperties.filter(item=>/^sign-[0-9]+$/.test(item.name));summaryFacts.push(["Evidence",signs.length?`${signs.length} subject-specific causal Sign${signs.length===1?"":"s"}`:"No subject-specific Signs; plan-level evidence remains below"]);}
  if(!visible.length&&state.lens!=="plot"&&state.lens!=="signs")summaryFacts.push(["Layer",`No ${state.lens} facts for this subject; semantic selection retained`]);
  presentDefinitions("selection-summary",summaryFacts);
  const exactFacts=[["Face subject",identity],["Supplied name",subject.name],...selectedProperties.map(item=>[item.name,propertyText(item.value)])];
  if(depth==="Exact"){const manifestation=state.snapshot.renderer.manifestation;exactFacts.push(["Body",state.snapshot.face.basis.body_id],["Wake",state.snapshot.face.basis.wake_id],["Source Plan",state.snapshot.face.basis.plan_id],["Source Play",state.snapshot.face.basis.active_play_id],["Renderer Plan",manifestation.plan_id],["Renderer Play",manifestation.active_play_id],["Manifestation",manifestation.manifestation_id],["Manifestation lifecycle",manifestation.lifecycle]);}
  presentDefinitions("selection-exact",exactFacts);
  renderSemanticActions(identity);
  renderAuthoringActions(subject);
  renderTimeline(subject);
  renderWatches(subject);
}

function watchValue(entry){
  if(!entry)return "No retained observation";
  if(entry.fault_code!==null&&entry.fault_code!==undefined)return `Fault ${entry.fault_code}`;
  return entry.value?.summary??entry.event;
}
function milli(value){return value==null?"missing":(value/1000).toFixed(3);}
function learnedPlot(detail,label){
  const figure=document.createElement("figure"),svg=document.createElementNS("http://www.w3.org/2000/svg","svg"),caption=document.createElement("figcaption"),points=detail.points??detail.trajectory??[],present=points.filter(point=>point.value_milli!=null);figure.className="learned-plot";svg.setAttribute("viewBox","0 0 240 84");svg.setAttribute("role","img");svg.setAttribute("aria-label",label);caption.textContent=`${points.length} retained points · ${detail.evicted_points??0} evicted`;
  if(present.length){const values=present.flatMap(point=>[point.value_milli,point.lower_milli,point.upper_milli].filter(value=>value!=null)),minimum=Math.min(...values),maximum=Math.max(...values),span=Math.max(1,maximum-minimum),x=index=>10+index*Math.max(1,220/Math.max(1,points.length-1)),y=value=>74-(value-minimum)*64/span;const bands=present.filter(point=>point.lower_milli!=null&&point.upper_milli!=null);if(bands.length>1){const polygon=document.createElementNS(svg.namespaceURI,"polygon"),upper=bands.map(point=>`${x(points.indexOf(point))},${y(point.upper_milli)}`),lower=[...bands].reverse().map(point=>`${x(points.indexOf(point))},${y(point.lower_milli)}`);polygon.setAttribute("points",[...upper,...lower].join(" "));polygon.setAttribute("class","uncertainty-band");svg.append(polygon);}let segment=[];const flush=()=>{if(segment.length){const line=document.createElementNS(svg.namespaceURI,"polyline");line.setAttribute("points",segment.join(" "));line.setAttribute("class","signal-line");svg.append(line);segment=[];}};points.forEach((point,index)=>{if(point.value_milli==null){flush();const gap=document.createElementNS(svg.namespaceURI,"line");gap.setAttribute("x1",x(index));gap.setAttribute("x2",x(index));gap.setAttribute("y1","8");gap.setAttribute("y2","76");gap.setAttribute("class","signal-gap");svg.append(gap);return;}segment.push(`${x(index)},${y(point.value_milli)}`);});flush();for(const [index,point] of points.entries()){if(point.value_milli==null)continue;const dot=document.createElementNS(svg.namespaceURI,"circle");dot.setAttribute("cx",x(index));dot.setAttribute("cy",y(point.value_milli));dot.setAttribute("r","3");dot.dataset.disposition=point.disposition;svg.append(dot);}}
  figure.append(svg,caption);return figure;
}
function learnedProjectionEntry(projection){const detail=projection.detail,definitions=[["Observation sequence",projection.observation_sequence],["Face bound",`${projection.max_updates_per_second} updates/s · ${projection.dropped_updates} dropped`]];let plot=null;if(projection.projection==="signal"){definitions.push(["Stream",`${detail.role} · ${detail.channel} · ${detail.unit}`],["Clock",detail.clock_identity],["Alignment",detail.alignment.status==="related"?`related by ${detail.alignment.relation_evidence}`:detail.alignment.status],["Continuity",detail.continuity]);plot=learnedPlot(detail,`${detail.role} ${detail.channel} trajectory`);}else if(projection.projection==="tensor")definitions.push(["Tensor",`${detail.dtype} [${detail.shape.join(" × ")}] · ${detail.total_bytes} bytes`],["Axes",detail.axes.map(axis=>`${axis.role}:${axis.length}${axis.unit?` ${axis.unit}`:""}`).join(", ")],["Bounded slice",`${detail.bounded_slice_milli.map(milli).join(", ")}${detail.slice_truncated?" … truncated":""}`],["Resource",detail.resource_identity]);else if(projection.projection==="probabilistic")definitions.push(["Disposition",detail.disposition],["Posterior",`mean ${milli(detail.mean_milli)} · σ ${milli(detail.standard_deviation_milli)}`],["Samples",`${detail.sample_count} · ${detail.seed_profile} · ${detail.approximation}${detail.truncated?" · truncated":""}`],["Alternatives",detail.alternatives.map(item=>`${item.label} ${milli(item.value_milli)} (${(item.weight_millionths/10000).toFixed(1)}%)`).join(", ")]);else if(projection.projection==="state")definitions.push(["Generation",`${detail.generation} · step ${detail.step}`],["Transition",detail.transition],["Current",detail.value_identity],["Candidate",detail.candidate_identity]);else if(projection.projection==="training")definitions.push(["Training",`${detail.phase} · step ${detail.step} · ${detail.work_units} work units`],["Batch",`${detail.split_identity} · ${detail.batch_identity}`],["Objectives",`${detail.objectives.map(item=>`${item.name} ${milli(item.value_milli)}`).join(" + ")} = ${milli(detail.total_loss_milli)}`],["Checkpoint",detail.checkpoint_event],["Pressure",detail.pressure]);else if(projection.projection==="dynamics"){definitions.push(["Interval",`${detail.start_tick}–${detail.end_tick} on ${detail.clock_identity}`],["Solver",`${detail.solver_work} work · tolerance ${detail.tolerance_millionths} ppm · error ${detail.estimated_error_millionths} ppm${detail.truncated?" · truncated":""}`],["Refusal",detail.refusal]);plot=learnedPlot(detail,"continuous dynamics trajectory");}return {entry:{title:projection.projection,details:[],definitions,disclosureLabel:"Exact learned projection",actions:[],annotate:artifact=>{artifact.classList.add("learned-watch");artifact.dataset.projection=projection.projection;}},plot};}
function renderTimeline(subject){
  renderExecutionControl(subject);
  const section=document.querySelector("#debugger-timeline"),timeline=state.snapshot?.timeline,projection=state.snapshot?.timeline_projection,debug=state.snapshot?.navigation?.cursor.aspect==="Signs";section.hidden=!debug;if(!timeline||!projection){presentSharedStatus("timeline-status","No retained observations available.");presentSharedStatus("timeline-gap","");presentActions("timeline-actions",[]);sharedFace.boundedArtifacts("timeline-events",[]);return;}
  const controls=[];const control=(label,action,disabled=false)=>controls.push({label,disabled,run:()=>dispatchTimeline(action)});
  control(projection.mode==="live"?"Pause visualization":"Visualization paused","pause",projection.mode!=="live");control("Previous event","previous",projection.cursor==null||projection.cursor===0);control("Next event","next",projection.cursor==null||projection.cursor===timeline.events.length-1);control("Jump live","jump-live",projection.mode==="live");
  const hasSubject=subject&&timeline.events.some(event=>event.subject===subject.identity||event.related_subject===subject.identity);if(hasSubject)controls.push({label:"Focus events for exact subject",run:()=>dispatchTimeline("filter-subject",{subject:subject.identity})});if(timeline.subject_filter)controls.push({label:"Show all events",run:()=>dispatchTimeline("clear-filter")});if(projection.cursor!=null){controls.push({label:"Trace upstream",run:()=>dispatchTimeline("trace-upstream")},{label:"Trace downstream",run:()=>dispatchTimeline("trace-downstream")});}if(timeline.trace)controls.push({label:"Clear causal trace",run:()=>dispatchTimeline("clear-trace")});presentActions("timeline-actions",controls);
  presentSharedStatus("timeline-status",`${projection.mode==="live"?"Following live observations":"Debugger replay paused; execution is not paused"} · ${timeline.events.length} of 128 events · cursor ${projection.cursor_sequence??"none"} · ${timeline.retained_bytes} of 65536 bytes`);
  const traceGap=timeline.trace?.missing_parent_sequences?.length?` Causal history unavailable for parent sequence ${timeline.trace.missing_parent_sequences.join(", ")}; no topology edge was substituted.`:"";const gapText=(timeline.gap?`Replay is incomplete: ${timeline.gap.dropped_records} observations lost before sequence ${timeline.gap.first_retained_sequence}. Exact reconstruction across this gap is unavailable.`:timeline.evicted_events?`${timeline.evicted_events} oldest events evicted; available range begins at sequence ${timeline.events[0]?.sequence}.`:"")+traceGap;presentSharedStatus("timeline-gap",gapText,timeline.gap?"missing-evidence":timeline.evicted_events?"warning-status":"status");
  const traceSteps=new Map((timeline.trace?.steps??[]).map((step,position)=>[step.event_index,position+1]));sharedFace.boundedArtifacts("timeline-events",timeline.events.map((event,index)=>({event,index,traceNumber:traceSteps.get(index)})).filter(({event})=>!timeline.subject_filter||event.subject===timeline.subject_filter||event.related_subject===timeline.subject_filter).map(({event,index,traceNumber})=>{const label=`${traceNumber?`trace ${traceNumber} · `:""}seq ${event.sequence} · ${event.event}`;return {title:label,details:[],definitions:[["Subjects",`${event.subject}${event.related_subject?` · related ${event.related_subject}`:""}`],["Host and Plot",`${event.host} · ${event.plot}`],["Execution",`Body ${event.execution.body.join("")} · Plan ${event.execution.plan.join("")} · Play ${event.execution.play.join("")}${event.invocation_sequence!=null?` · Invocation ${event.invocation_sequence}`:""}`],["Value",watchValue(event)]],disclosureLabel:"Exact retained event",actions:[{label,run:()=>dispatchTimeline("select-event",{index}),annotate:button=>{const artifact=button.closest('[data-application-component="artifact"]');artifact.setAttribute("aria-current",String(projection.cursor===index));artifact.dataset.causalTrace=traceNumber?"exact":"unrelated";}}]};}));
}
function renderExecutionControl(subject){
  const section=document.querySelector("#debugger-control"),control=state.snapshot?.debugger_control,debug=state.snapshot?.navigation?.cursor.aspect==="Signs";section.hidden=!debug;if(!control){presentSharedStatus("control-status","Execution control unavailable.","missing-evidence");presentActions("control-actions",[]);return;}const selected=subject?.identity,eligible=control.eligible_subjects.includes(selected),actions=[];let status;if(control.state==="suspended"){status=`Execution actually suspended before Gear start at ${control.suspended_subject}. This is runtime suspension, not visualization replay pause.`;actions.push({label:"Resume execution",run:()=>dispatchDebuggerControl("resume")});}else if(control.state==="running"){status="Execution running. Pausing the timeline does not suspend this play.";if(eligible)actions.push({label:"Break here",run:()=>dispatchDebuggerControl("break-here",selected)});}else status=`Execution control ${control.state}: ${control.reason??"the exact execution context is unavailable"}`;presentSharedStatus("control-status",status,control.state==="running"||control.state==="suspended"?"status":"warning-status");presentActions("control-actions",actions);
}
function renderWatches(subject){
  const section=document.querySelector("#debugger-watches"),plots=section.querySelector(".learned-plot-list"),set=state.snapshot?.watches,debug=state.snapshot?.navigation?.cursor.aspect==="Signs";plots.replaceChildren();section.hidden=!debug;if(!set){presentSharedStatus("watch-status","No debugger Watches available.","missing-evidence");presentActions("watch-actions",[]);sharedFace.boundedArtifacts("watch-list",[]);sharedFace.boundedArtifacts("watch-history",[]);sharedFace.boundedArtifacts("learned-watch-list",[],3);return;}
  const selected=subject?.identity,eligible=set.eligible_subjects.some(([identity])=>identity===selected),current=set.watches.find(watch=>watch.subject===selected);
  const actions=[];
  if(eligible&&selected){
    if(current){actions.push({label:"Remove Watch",run:()=>dispatchWatch("remove",selected)},{label:"Clear Watch history",run:()=>dispatchWatch("clear-history",selected)});}
    else actions.push({label:"Watch",run:()=>dispatchWatch("add",selected)});
  }
  presentActions("watch-actions",actions);presentSharedStatus("watch-status",`${set.watches.length} of 8 Watches · sequence-domain rates only`);
  const summaries=[],history=[],learned=[];for(const watch of set.watches){
    const replay=state.snapshot.timeline_projection?.watch_states.find(candidate=>candidate.subject===watch.subject),shown=replay?.historical?{...watch,latest:replay.latest}:watch;
    const details=[];if(watch.lifecycle!=="current")details.push(watch.lifecycle==="missing"?"Exact watched subject is no longer present.":"Historical Watch from a replaced execution; not current.");if(watch.telemetry_gap)details.push(`History incomplete: ${watch.telemetry_gap.dropped_records} observations lost before sequence ${watch.telemetry_gap.first_retained_sequence}.`);
    summaries.push({title:`Watch ${watch.subject}`,details,definitions:[["State and latest",`${replay?.historical?"historical replay":watch.lifecycle} · ${watchValue(shown.latest)}`],["Kind and type",`${shown.latest?.value?.kind??(shown.latest?.fault_code!=null?"fault":shown.latest?.event)??"not present"} · ${shown.latest?.value?.type_identity??"not present"}${shown.latest?.value?.truncated?` · Truncated bounded preview of ${shown.latest.value.total_bytes} bytes`:""}`],["Updates",`${watch.update_count} · Latest sequence ${shown.latest?.sequence??"not present"} · ${replay?.historical?"Historical cursor; live rate not shown":watch.rate?`${watch.rate.updates} updates / ${watch.rate.sequence_span} sequence steps`:"Unavailable without an authoritative time basis"}`]],disclosureLabel:"Exact Watch state",actions:[{label:`Watch ${watch.subject}`,run:()=>dispatchWatch("focus",watch.subject).then(()=>select(watch.subject)),annotate:button=>{const artifact=button.closest('[data-application-component="artifact"]');artifact.classList.add("watch-card");artifact.setAttribute("aria-current",String(set.focused_subject===watch.subject));}}]});
    for(const entry of watch.history)history.push({title:`seq ${entry.sequence} · ${entry.event}`,details:[],definitions:[["Exact subject",watch.subject],["Execution",`Body ${watch.execution.body.join("")} · Plan ${watch.execution.plan.join("")} · Play ${watch.execution.play.join("")}`],["Sequence",entry.sequence],["Event and value",`${entry.event} · ${watchValue(entry)}`]],disclosureLabel:"Exact retained Watch observation",actions:[]});
    for(const projection of watch.learned_projections??[]){const projected=learnedProjectionEntry(projection);learned.push(projected.entry);if(projected.plot)plots.append(projected.plot);}
  }sharedFace.boundedArtifacts("watch-list",summaries);sharedFace.boundedArtifacts("watch-history",history);sharedFace.boundedArtifacts("learned-watch-list",learned,3);
}

let navigationRequestSequence=0;
const navigationHeading=document.querySelector(".canvas-heading");
const shellMasthead=document.querySelector('[data-application-slot="product-masthead"]');
const shellNavigation=document.querySelector('nav[aria-label="Patchbay workspace"]');
const workspaceFooter=document.querySelector("#workspace-footer");
function reserveNavigationHeading(){
  // Read in dependency order: each bounded band positions the next one.
  for(const [name,node] of [["masthead",shellMasthead],["shell-navigation",shellNavigation],["navigation",navigationHeading]]){
    const value=`${Math.ceil(node.getBoundingClientRect().bottom)}px`,key=`--patchbay-${name}-bottom`;
    if(document.documentElement.style.getPropertyValue(key)!==value)document.documentElement.style.setProperty(key,value);
  }
  const footerHeight=`${Math.ceil(innerHeight-workspaceFooter.getBoundingClientRect().top)}px`;
  if(document.documentElement.style.getPropertyValue("--patchbay-footer-height")!==footerHeight)
    document.documentElement.style.setProperty("--patchbay-footer-height",footerHeight);
}
const shellBandObserver=new ResizeObserver(reserveNavigationHeading);
for(const node of [shellMasthead,shellNavigation,navigationHeading,workspaceFooter])shellBandObserver.observe(node);
window.addEventListener("resize",reserveNavigationHeading);
reserveNavigationHeading();
const updateWorkspaceControls=installWorkspaceControls(document.querySelector("#workspace-controls"),()=>state.selected,selectLens,()=>navigationRequestSequence);
configureFlowWorkspaceValidator(async document=>{
  const response=await fetch(apiUrl("workspace"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(document)});
  const result=await response.json();
  if(!response.ok)throw new Error(result.diagnostic??"Workspace admission refused");
});
function workspaceChanged(status){
  updateWorkspaceControls(status);
  // Status notifications can arrive from an older React render. Explicit
  // layout controls restore their lens; notifications must not undo navigation.
}
async function authoringQuery(query,fields){
  const basis=state.snapshot.authoring;
  const response=await fetch(apiUrl("authoring-query"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({query,revision:basis.source_revision,expanded_plot_id:basis.expanded_plot_id,...fields})});
  const result=await response.json();
  if(!response.ok)throw new Error(result.diagnostic??`Authoring query HTTP ${response.status}`);
  if(authoringBasis(state.snapshot.authoring)!==authoringBasis(basis))throw new Error("Authoring query names a stale checked Plot");
  return result;
}
async function beginCord(semantic,identity){
  const request=(state.cordQuerySequence??0)+1;state.cordQuerySequence=request;
  try{
    const result=await authoringQuery("connections",{source:semantic});
    if(state.cordQuerySequence!==request)return;
    state.cordSource=semantic;state.cordCandidates=result.candidates;state.cordBasis=authoringBasis(state.snapshot.authoring);
    state.snapshot.authoring.connection_candidates=result.candidates;
    render(state.snapshot);
    displaySelection(identity);
  }catch(error){if(state.cordQuerySequence===request)presentStatus(error.message,"failure-status");}
}
function renderAuthoringActions(subject){
  const authoring=state.snapshot.authoring,nodes=[{parent:null,component:"stack",key:"authoring",text:"",action:null}],actions=[],callbacks=[];
  const addAction=(event,run)=>{const index=actions.length;actions.push({id:`authoring-${index}`,event});callbacks.push(run);return index;};
  const addButton=(label,run)=>nodes.push({parent:0,component:"button",key:`button-${nodes.length}`,text:label,action:addAction("activate",run)});
  if(!authoring||!subject){present();return;}
  const semantic=semanticIdentity(subject.identity);
  if(subject.role==="Gear"){
    addButton("Duplicate Gear",()=>authoringEdit("duplicate-gear",semantic));addButton("Remove Gear",()=>authoringEdit("remove-gear",semantic));
  }else if(subject.role==="Port"){
    const direction=property(subject.identity,"direction")?.value?.Text;
    if(state.rerouteCord)addButton("Reroute armed Cord here",()=>{const cord=state.rerouteCord;state.rerouteCord=null;return authoringEdit("reroute-cord",cord,{secondary:semantic});});
    if(direction==="outgoing")addButton(state.cordSource===semantic?"Cord source selected":"Start Cord here",()=>beginCord(semantic,subject.identity));
    if(direction==="receiving"&&state.cordSource&&state.cordBasis===authoringBasis(authoring)){
      const candidate=state.cordCandidates?.find(item=>item.sink_identity===semantic);
      if(candidate?.compatible)addButton("Connect selected output here",()=>{const source=state.cordSource;state.cordSource=null;return authoringEdit("connect-ports",source,{secondary:semantic});});
      else nodes.push({parent:0,component:"paragraph",key:"compatibility",text:candidate?.diagnostic??"No checked destination",action:null});
      for(const adapter of candidate?.adapters??[]){
        nodes.push({parent:0,component:"paragraph",key:`adapter-${adapter.kind_id}`,text:`Explicit adapter: ${adapter.kind_id} · ${adapter.input_port} → ${adapter.output_port}. Place it, then explicitly connect both Cords.`,action:null});
        addButton(`Place adapter ${adapter.kind_id}`,()=>authoringEdit("place-gear",adapter.kind_id));
      }
    }
  }else if(subject.role==="Cord"){
    addButton("Remove Cord",()=>authoringEdit("remove-cord",semantic));addButton("Reroute one endpoint",()=>{state.rerouteCord=semantic;displaySelection(subject.identity);});
  }
  present();
  if(subject.role==="Port" && !state.cordSource && authoring.available_frequency_inputs?.includes(semantic)){
    renderConfigurationFields(document.querySelector("#authoring-actions"),
      [{key:"frequency",value:{Quantity:{source:""}},rule:"Positive frequency"}],
      async (_,value)=>authoringEdit("keep-frequency",semantic,{value}),
      {label:"Initial frequency",help:"Enter a positive frequency, such as 440Hz. The value lasts for this Play.",buttonText:"Keep frequency"});
  }
  if(subject.role==="Gear"){
    const kind=property(subject.identity,"kind-id")?.value?.Identity,entry=authoring.palette.find(item=>item.kind_id===kind);
    const fields=(entry?.configuration??[]).map(field=>({...field,value:authoring.configuration.find(current=>current.gear_identity===semantic&&current.key===field.key)?.value??field.default_value}));
    renderConfigurationFields(document.querySelector("#authoring-actions"),fields,async(key,value)=>{
      const gear=semantic.slice(semantic.lastIndexOf("/")+1);
      const result=await authoringQuery("configuration",{gear,key,value});
      if(!result.valid)throw new Error(result.diagnostic);
      return authoringEdit("configure-gear",semantic,{key,value});
    });
  }
  function present(){sharedFace.present("authoring-actions",{actions,nodes},{async onEvent(event){try{await callbacks[Number(event.action.slice("authoring-".length))]?.(event);}catch(error){presentStatus(error.message,"failure-status");}}});}
}
function lensProperty(lens,name){if(lens==="world")return ["body-id","part-id","candidate-id","membership-state","membership-proof","current","current-body","this-host","opened","freshness-sequence","source-document-id","checked-plot-id","offer-generation","profile-id","capability-count","resource-count","planner-capability-count","capability-id","kind-id","operational-state","availability","freshness","line-id","binding-id","source-host-id","source-boot-id","sink-host-id","sink-boot-id","base","in-plan","playing","activity","evidence-class","candidate-state","lifecycle","auto-run","stage","authority-state","refusal","disposition"].includes(name)||name.startsWith("resource-")||name.startsWith("maximum-");if(lens==="plot")return !["plan-id","plan-status","realization-layer","placement-id","host-id","boot-id","implementation-id","artifact-id","execution-profile-id","runtime-name","runtime-version","model-name","model-content-id","quantization","admitted-capacity","active-play-id","play-state","pressure","line-id","line","base","base-instance-id"].includes(name)&&!name.startsWith("resource-")&&!name.startsWith("sign-");if(lens==="plan")return ["plan-status","realization-layer","placement-id","host-id","boot-id","implementation-id","artifact-id","execution-profile-id","runtime-name","runtime-version","model-name","model-content-id","quantization","offer-generation","admitted-capacity","line-id","line","base","base-instance-id"].includes(name)||name.startsWith("resource-")||name.startsWith("maximum-");if(lens==="play")return ["active-play-id","play-state","sign-count","pressure","activity","disposition","request-id","run-id","stage","authority-state","effect-id"].includes(name);if(lens==="signs")return ["evidence-class","effect-id","request-id"].includes(name)||name.startsWith("sign-");return false;}

async function dispatchInteraction(input,faceBasis=currentFaceBasis()){
  const next=requireSnapshot(await face.interact({...faceBasis,...input}));render(next);return next;
}
async function dispatchBodyWorkload(action){
  const workbench=state.snapshot.body_workbench;if(!workbench)throw new Error("Body workload is unavailable");
  const response=await fetch(apiUrl("body-workload"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,workload_revision:workbench.current.workload_revision,action_id:action.identity})});
  if(!response.ok)throw new Error(`Body workload HTTP ${response.status}`);
  const next=requireSnapshot(await response.json());render(next);return next;
}
async function saveBodyEvidence(){
  const workbench=state.snapshot.body_workbench;if(!workbench)throw new Error("Body evidence is unavailable");
  const response=await fetch(apiUrl("body-evidence"),{cache:"no-store"});if(!response.ok)throw new Error(`Body evidence HTTP ${response.status}`);
  const bytes=new Uint8Array(await response.arrayBuffer());if(bytes.length===0||bytes.length>65536)throw new Error("Body evidence exceeds the download bound");
  const evidence=JSON.parse(new TextDecoder().decode(bytes));if(evidence.body_id!==workbench.body_id||!Array.isArray(evidence.records))throw new Error("Body evidence does not match the attached Body");
  const url=URL.createObjectURL(new Blob([bytes],{type:"application/json"}));const link=document.createElement("a");link.href=url;link.download=`conduit-body-${workbench.body_id}.json`;link.click();URL.revokeObjectURL(url);state.savedEvidenceBody=workbench.body_id;state.savedEvidenceRevision=workbench.evidence_revision;renderBodyEvidenceStatus(workbench);
}
function renderBodyEvidenceStatus(workbench){
  const status=document.querySelector("#body-evidence-status");if(state.savedEvidenceBody!==workbench.body_id){state.savedEvidenceBody=workbench.body_id;state.savedEvidenceRevision=workbench.evidence_revision;}
  status.textContent=state.savedEvidenceRevision===workbench.evidence_revision?`Evidence revision ${workbench.evidence_revision} matches the saved biography.`:`Evidence revision ${workbench.evidence_revision} has unsaved Body changes.`;
}
function hasUnsavedBodyEvidence(){const workbench=state.snapshot?.body_workbench;return Boolean(workbench&&state.savedEvidenceBody===workbench.body_id&&state.savedEvidenceRevision!==workbench.evidence_revision);}
let pendingNavigation=0;
function fenceNavigationControls(pending){for(const root of document.querySelectorAll("#structured-navigator,#subjects,#place-controls,#aspect-controls,#flow-root")){root.inert=pending;root.setAttribute("aria-busy",String(pending));}}
async function dispatchNavigation(operation){
  const navigation=state.snapshot.navigation;if(!navigation)throw new Error("portable navigation is unavailable");
  navigationRequestSequence+=1;
  pendingNavigation+=1;fenceNavigationControls(true);
  try{
  const response=await fetch(apiUrl("navigation"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,navigation_id:navigation.navigation.identity,operation})});
  if(!response.ok)throw new Error(`navigation delivery HTTP ${response.status}`);
  const next=requireSnapshot(await response.json());render(next);return next;
  }finally{pendingNavigation-=1;fenceNavigationControls(pendingNavigation>0);}
}
async function dispatchWatch(action,subject){
  const watches=state.snapshot.watches;if(!watches)throw new Error("debugger Watches are unavailable");const response=await fetch(apiUrl("debugger-watch"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,watch_revision:watches.revision,action,subject})});if(!response.ok)throw new Error(`debugger Watch HTTP ${response.status}`);const next=requireSnapshot(await response.json());render(next);return next;
}
let timelineDispatch=Promise.resolve();
function dispatchTimeline(action,extra={}){
  const run=timelineDispatch.then(async()=>{const timeline=state.snapshot.timeline;if(!timeline)throw new Error("debugger timeline is unavailable");const response=await fetch(apiUrl("debugger-timeline"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,timeline_revision:timeline.revision,action,...extra})});if(!response.ok)throw new Error(`debugger timeline HTTP ${response.status}`);const next=requireSnapshot(await response.json());render(next);return next;});timelineDispatch=run.catch(()=>{});return run;
}
async function dispatchDebuggerControl(action,subject){
  const control=state.snapshot.debugger_control;if(!control)throw new Error("runtime debugger control is unavailable");const response=await fetch(apiUrl("debugger-control"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,control_revision:control.revision,action,...(subject?{subject}: {})})});if(!response.ok)throw new Error(`debugger control HTTP ${response.status}`);const next=requireSnapshot(await response.json());render(next);return next;
}
async function closeSubordinateSurfaces(except){
  if(except!=="inspector"){state.inspectorOpen=false;document.body.dataset.inspectorOpen="false";document.querySelector("#toggle-inspector").setAttribute("aria-expanded","false");}
}
async function select(identity,{reveal=false}={}){await closeSubordinateSurfaces("inspector");state.inspectorOpen=true;state.inspectorDepth=Boolean(state.snapshot.navigation);const next=await (state.snapshot.navigation?dispatchNavigation({kind:"focus",subject:identity,depth:"Detail"}):dispatchInteraction({kind:"select",subject:identity}));if(reveal)document.querySelector("#inspector").scrollTop=0;return next;}
function dispatchSemanticAction(action,faceBasis=currentFaceBasis()){return dispatchInteraction({kind:"invoke",action_id:action.identity},faceBasis);}

async function openPlot(identity){
  const action=semanticActions(identity).find(candidate=>candidate.intent==="conduit.intent/open@1");
  if(!action||!actionAvailability(action).available)throw new Error("Plot OPEN is unavailable");
  requireAuthoringSuccess(await dispatchSemanticAction(action));
  state.inspectorOpen=false;
  document.body.dataset.inspectorOpen="false";
  document.querySelector("#toggle-inspector").setAttribute("aria-expanded","false");
  if(matchMedia("(max-width:1000px)").matches){document.body.dataset.paletteOpen="false";document.querySelector("#toggle-palette").setAttribute("aria-expanded","false");}
}

function renderPlotPalette(){
  const list=document.querySelector("#plot-results"),focusedPlot=document.activeElement?.dataset?.plot,query=state.formQuery.trim().toLocaleLowerCase(),all=projectedSubjects("Plot");
  const visible=all.filter(subject=>[subject.name,...texts(subject.identity)].join(" ").toLocaleLowerCase().includes(query));
  sharedFace.boundedActionList("plot-results","Available plots",visible.map(subject=>({identity:subject.identity,text:subject.name,detail:texts(subject.identity)[0]??subject.name,run:()=>openPlot(subject.identity),annotate:button=>{button.dataset.plot=subject.identity;button.dataset.subject=subject.identity;button.setAttribute("aria-label",`Open Plot ${subject.name}`);}})));
  presentSharedStatus("plot-results-status",`${visible.length} of ${all.length} Plots available`);
  if(focusedPlot)list.querySelector(`[data-plot="${CSS.escape(focusedPlot)}"]`)?.focus();
}

function cancelPalettePlacement(){
  const kind=state.palettePlacement?.entry.kind_id;state.palettePlacement=null;
  document.querySelector("#gear-construction").hidden=true;
  if(kind)document.querySelector(`[data-kind="${CSS.escape(kind)}"]`)?.focus();
}
function beginPalettePlacement(entry){
  const field=(entry.configuration??[]).find(field=>field.rule?.DataLabel);
  if(!field)return authoringEdit("place-gear",entry.kind_id);
  const basis=authoringBasis(state.snapshot.authoring);
  state.palettePlacement={entry,basis};
  const section=document.querySelector("#gear-construction"),root=document.querySelector("#gear-construction-fields");
  section.hidden=false;root.replaceChildren();
  document.querySelector("#gear-construction-title").textContent=`Name the data for ${entry.name}`;
  renderConfigurationFields(root,[{...field,value:{Text:""}}],async(key,value)=>{
    const label=value.Text;
    if(typeof label!=="string"||!label.trim()||/[\u0000-\u001f\u007f-\u009f]/u.test(label)||new TextEncoder().encode(label).length>field.rule.DataLabel.maximum)
      throw new ConfigurationValueError(`Enter a data name within ${field.rule.DataLabel.maximum} bytes, without control characters.`);
    if(authoringBasis(state.snapshot.authoring)!==basis)throw new Error("The Plot changed. Choose the Gear again.");
    const next=await authoringEdit("place-gear",entry.kind_id,{data_label:label});
    if(next.interaction.last_disposition!=="Succeeded")throw new Error(`Placement ${next.interaction.last_disposition}`);
    state.palettePlacement=null;section.hidden=true;
    presentSharedStatus("gear-results-status",`Placed ${entry.name} for ${label}`,"success-status");
  },{label:"Data name",help:"Name the data this Face Gear will show.",buttonText:"Place Gear",successText:"Gear placed"});
  root.querySelector("input")?.focus();
}
function renderGearPalette(){
  if(state.palettePlacement&&state.palettePlacement.basis!==authoringBasis(state.snapshot.authoring))cancelPalettePlacement();
  const list=document.querySelector("#gear-results"),focused=document.activeElement?.dataset?.kind,all=state.snapshot.authoring?.palette??[],query=state.gearQuery.trim().toLocaleLowerCase();
  const signature=JSON.stringify([query,all.map(entry=>[entry.kind_id,entry.kind_contract_revision,entry.authorable,entry.name,entry.summary,entry.category,entry.tags,entry.icon])]);
  if(state.gearPaletteSignature===signature)return;
  state.gearPaletteSignature=signature;
  const visible=all.filter(entry=>[entry.name,entry.kind_id,entry.summary,entry.category,...entry.tags,...entry.inputs.map(port=>`${port.identity} ${port.info}`),...entry.outputs.map(port=>`${port.identity} ${port.info}`)].join(" ").toLocaleLowerCase().includes(query)).sort((left,right)=>Number(right.authorable)-Number(left.authorable)||left.name.localeCompare(right.name));
  sharedFace.boundedActionList("gear-results","Available gear Kinds",visible.map(entry=>({identity:entry.kind_id,text:`${entry.name} · ${entry.category}`,detail:boundedFaceText(`${entry.summary} · ${entry.inputs.length} in · ${entry.outputs.length} out${entry.authorable?"":" · unavailable in this authoring profile"}`),run:()=>entry.authorable&&beginPalettePlacement(entry),annotate:button=>{button.dataset.kind=entry.kind_id;button.disabled=!entry.authorable;button.setAttribute("aria-label",`Place ${entry.name} Gear`);}})));presentSharedStatus("gear-results-status",`${visible.length} of ${all.length} Gears available · ${visible.filter(entry=>entry.authorable).length} ready to place`);if(focused)list.querySelector(`[data-kind="${CSS.escape(focused)}"]`)?.focus();
}

function movePlotFocus(event){
  if(!["ArrowDown","ArrowUp","Home","End"].includes(event.key))return;
  const buttons=[...document.querySelectorAll("#plot-results button")];if(!buttons.length)return;
  event.preventDefault();const current=buttons.indexOf(document.activeElement),index=event.key==="Home"?0:event.key==="End"?buttons.length-1:event.key==="ArrowDown"?Math.min(buttons.length-1,current+1):Math.max(0,current<0?buttons.length-1:current-1);buttons[index].focus();
}

async function dispatchEntranceTransition(action,subject){
  const response=await fetch(apiUrl("front-door-transition"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,revision:state.snapshot.revision,action:action==="Birth"?"birth":action.toLowerCase(),subject})});
  if(!response.ok)throw new Error(`front-door transition HTTP ${response.status}`);
  const next=requireSnapshot(await response.json());render(next);return next;
}

async function dispatchFrontDoorAction(action){
  const controls=document.querySelector("#front-door-actions");presentSharedStatus("front-door-feedback",`${action} pending…`,"warning-status");controls.setAttribute("aria-busy","true");
  try{const intent=`conduit.intent/${action.toLowerCase()}@1`,semantic=state.snapshot.face.actions.find(candidate=>candidate.intent===intent);if(!semantic)throw new Error(`current Face does not expose ${action}`);const next=await dispatchSemanticAction(semantic),disposition=next.interaction.last_disposition;presentSharedStatus("front-door-feedback",`${action} ${disposition}`,disposition.startsWith("Refused")?"refused-evidence":"success-status");}
  catch(error){presentSharedStatus("front-door-feedback",`${action} failed without closing Patchbay: ${error.message}`,"failed-evidence");}
  finally{controls.removeAttribute("aria-busy");}
}

const partsActionLabels={Inspect:"Inspect",Admit:"Admit",Refuse:"Refuse",Revoke:"Revoke",SpawnBrowserPart:"+ Browser Part",Replan:"Plan again"};
async function dispatchPartsAction(action,target){
  const feedback=document.querySelector("#parts-feedback");presentSharedStatus("parts-feedback",`${partsActionLabels[action]??action} pending…`,"warning-status");feedback.dataset.disposition="pending";document.querySelector("#parts").setAttribute("aria-busy","true");
  try{
    const response=await fetch(apiUrl("parts-interaction"),{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,body_id:state.snapshot.parts.body_id,action,target})});
    if(!response.ok)throw new Error(`Parts interaction delivery HTTP ${response.status}`);
    render(requireSnapshot(await response.json()));
  }catch(error){presentSharedStatus("parts-feedback",`Parts action failed without closing Patchbay: ${error.message}`,"failed-evidence");feedback.dataset.disposition="failed";}
  finally{document.querySelector("#parts").removeAttribute("aria-busy");}
}
function partsAction(action,target){return {label:partsActionLabels[action]??action,run:()=>dispatchPartsAction(action,target),annotate:button=>{button.dataset.partsAction=action;button.dataset.partsTarget=target;}};}
function renderParts(){
  const section=document.querySelector("#parts"),view=state.snapshot.parts;
  section.hidden=!view;if(!view)return;
  const focused=document.activeElement?.dataset?.partsAction?{action:document.activeElement.dataset.partsAction,target:document.activeElement.dataset.partsTarget}:null;
  document.querySelector("#parts-title").textContent=`Parts · ${shortId(view.body_id)}`;document.querySelector("#parts-lifecycle").textContent=view.awake?"AWAKE":"LULLED";
  const notice=document.querySelector("#parts-possibilities");notice.hidden=!view.new_realization_possibilities;presentSharedStatus("parts-possibilities",view.new_realization_possibilities?"New realization possibilities are available. The current plan remains unchanged until Plan again is explicitly requested.":"","warning-status");
  presentDefinitions("parts-truth",[["AVAILABLE",view.truth_explanation.available],["LINE READY",view.truth_explanation.line_ready],["LINE UNAVAILABLE",view.truth_explanation.line_unavailable],["IN PLAN",view.truth_explanation.in_plan],["PLAYING",view.truth_explanation.playing]]);
  sharedFace.boundedArtifacts("part-rows",view.parts.map(row=>({title:row.label,details:[`${row.state.toUpperCase()} · ${row.available?"AVAILABLE":"OFFLINE"}`,[row.in_plan?"IN PLAN":null,row.playing?"PLAYING":null].filter(Boolean).join(" · ")].filter(Boolean),actions:row.actions.map(action=>partsAction(action,row.details.part_id))})));
  sharedFace.boundedArtifacts("candidate-rows",view.wants_to_join.length?view.wants_to_join.map(row=>({title:row.label,details:[`${row.state.replace(/([A-Z])/g," $1").trim().toUpperCase()} · AVAILABLE`],actions:row.actions.map(action=>partsAction(action,row.candidate_id))})):[{title:"No candidates currently want to join.",details:[],actions:[]}]);
  presentActions("parts-actions",view.actions.map(action=>partsAction(action,view.body_id)));
  const selectedPart=view.parts.find(row=>row.details.part_id===state.snapshot.interaction.selected_part),selectedCandidate=view.wants_to_join.find(row=>row.candidate_id===state.snapshot.interaction.selected_candidate);let details;
  if(selectedPart){const d=selectedPart.details;details=[["Part",d.part_id],["Host",d.host_id],["Boot",d.boot_id],["Offer generation",d.offer_generation],["Capabilities",d.capabilities.map(item=>`${item.kind_id} (${item.capability_id})`).join(", ")||"none"],["Admission proof",d.proof_reference],["Plan placements",d.planned_placements.join(", ")||"none"],["Authority bindings",d.planned_authority_bindings],["Expected Signs",d.expected_signs]];}
  else if(selectedCandidate)details=[["Candidate",selectedCandidate.candidate_id],["Host",selectedCandidate.host_id],["Boot",selectedCandidate.boot_id],["Offer generation",selectedCandidate.offer_generation],["Capabilities",selectedCandidate.capability_offers.map(item=>`${item.kind_id} (${item.capability_id})`).join(", ")||"none"]];
  else details=[["Selection","Inspect a Part or candidate to disclose exact facts."]];
  presentDefinitions("parts-details",details);
  const feedback=document.querySelector("#parts-feedback"),disposition=(state.snapshot.interaction.parts_disposition??"").toLowerCase();presentSharedStatus("parts-feedback",state.snapshot.interaction.parts_feedback??"No Parts action requested.",disposition.includes("refused")?"refused-evidence":disposition.includes("failed")?"failed-evidence":disposition.includes("succeeded")?"success-status":"status");feedback.dataset.disposition=disposition;
  if(focused)document.querySelector(`[data-parts-action="${CSS.escape(focused.action)}"][data-parts-target="${CSS.escape(focused.target)}"]`)?.focus();
}

function shortId(value){return value&&value!=="unsupported"?`${value.slice(0,10)}…`:"not present";}
function renderStructuredNavigator(){
  const focused=document.activeElement?.dataset?.subject,entries=state.projected.subjects.map(subject=>({identity:subject.identity,text:`${subject.role}: ${subject.name}`,run:()=>select(subject.identity),annotate:button=>{button.dataset.subject=subject.identity;button.dataset.role=subject.role;}}));
  for(const follow of state.projected.follows.filter(candidate=>candidate.source_subject===state.projected.cursor.focus)){const destination=state.snapshot.face.subjects.find(subject=>subject.identity===follow.target_subject);if(!destination)throw new Error("portable FOLLOW destination is absent");entries.push({identity:follow.identity,text:`Follow ${follow.relationship} to ${destination.role}: ${destination.name}`,run:()=>dispatchNavigation({kind:"follow",relationship:follow.identity}),annotate:button=>button.dataset.follow=follow.identity});}
  sharedFace.boundedChoiceList("structured-subjects","Canonical Face subjects",entries,state.selected);
  if(focused)document.querySelector(`#structured-subjects [data-subject="${CSS.escape(focused)}"]`)?.focus();
}
function renderNavigationControls(){
  const bundle=state.snapshot.navigation;if(!bundle)return;
  const cursor=bundle.cursor,current=bundle.navigation.places.find(place=>place.place===cursor.place);
  const places=[{key:"back",label:"Back",run:()=>dispatchNavigation({kind:"back"}),annotate:button=>button.dataset.navigationBack="true"},...bundle.navigation.places.map((place,index)=>({key:`place-${index}`,label:place.name,run:()=>dispatchNavigation({kind:"enter",place:place.place}),annotate:button=>{button.dataset.place=place.place;}}))];
  sharedFace.navigation("place-controls","Available Places",places,`place-${bundle.navigation.places.findIndex(place=>place.place===cursor.place)}`);
  const aspectLabel=aspect=>({Plan:"Realization",Signs:"Debug"})[aspect]??aspect;
  sharedFace.navigation("aspect-controls","Available views",current.aspects.map((aspect,index)=>({key:`aspect-${index}`,label:aspectLabel(aspect.aspect),run:()=>dispatchNavigation({kind:"show",aspect:aspect.aspect}),annotate:button=>{button.dataset.aspect=aspect.aspect;}})),`aspect-${current.aspects.findIndex(aspect=>aspect.aspect===cursor.aspect)}`);
}
function selectLens(lens){const aspect=({world:"Structure",plot:"Structure",plan:"Plan",play:"Play",signs:"Signs"})[lens];return state.snapshot.navigation?dispatchNavigation({kind:"show",aspect}):Promise.resolve();}

function renderTemporalContext(){const section=document.querySelector("#temporal-context"),facts=state.snapshot.temporal_context;section.hidden=facts.length===0;sharedFace.boundedArtifacts("temporal-facts",facts.map(fact=>{const subject=state.snapshot.face.subjects.find(candidate=>candidate.identity===fact.subject);return {title:`${fact.relative_time} · ${fact.role.toLowerCase()}`,details:[],actions:[],disclosureLabel:"Exact time and clock provenance",definitions:[["Subject",subject.name],["Source",`${fact.source.ticks} ${fact.source.scale} · ${fact.source.clock_basis}`],["Reference",`${fact.reference.identity} · ${fact.reference.instant.ticks} ${fact.reference.instant.scale} · ${fact.reference.instant.clock_basis}`],["Sign",fact.sign_id]]};}));}
function renderCards(){const entries=[];for(const route of subjects("Route")){entries.push({title:`Route ${route.label}`,details:[],actions:[]});const routeFacts=texts(route.identity);for(let index=0;index<routeFacts.length;index+=32)entries.push({title:`${route.label} · route facts ${index+1}–${Math.min(index+32,routeFacts.length)}`,details:[],actions:[],exactValue:routeFacts.slice(index,index+32).join("\n"),disclosureLabel:"Exact route facts"});const candidates=state.snapshot.face.relationships.filter(item=>item.source===route.identity&&item.kind==="Contains").map(item=>state.snapshot.face.subjects.find(candidate=>candidate.identity===item.target)).filter(Boolean).flatMap(candidate=>[candidate.label,...properties(candidate.identity).map(item=>`  ${item.name}=${propertyText(item.value)}`)]);for(let index=0;index<candidates.length;index+=32)entries.push({title:`${route.label} · candidate evidence ${index+1}–${Math.min(index+32,candidates.length)}`,details:[],actions:[],exactValue:candidates.slice(index,index+32).join("\n"),disclosureLabel:"Exact route candidates"});}sharedFace.boundedArtifacts("route-cards",entries);}

function renderBodyWorkbench(workbench){
  const root=document.querySelector("#body-inspect"),summary=document.querySelector("#body-summary");root.hidden=!workbench;summary.replaceChildren(document.createTextNode(workbench?`Body: ${workbench.current.friendly_name}`:state.snapshot.face.basis.body_id?"Body overview":"No Body"));decorate(summary,"Body");if(!workbench)return;
  const current=workbench.current,history=workbench.history,planning=state.snapshot?.body_planning,runtimeAwake=Boolean(planning&&planning.lifecycle!=="Lulled");
  renderBodyEvidenceStatus(workbench);
  document.querySelector("#body-workbench-title").textContent=current.friendly_name;
  document.querySelector("#body-workbench-status").textContent=`Durable biography · ${current.status_line}${planning?` · runtime ${planning.lifecycle}`:""}${planning?.unavailable_proposal_sign_id?" · proposed placement unavailable":""}`;
  document.querySelector("#body-workbench-placement").textContent=current.placement_line;
  const action=document.querySelector("#body-workbench-action"),outstanding=planning?.execution_claims?.some(claim=>claim.phase==="Claimed"||claim.phase==="Started");action.textContent=current.salient_action;action.dataset.semanticAction=current.salient_action.toLowerCase();action.disabled=Boolean(outstanding);action.title=outstanding?"Finish or cancel the outstanding Body Play before Lull.":"";
  presentDefinitions("body-workbench-facts",[["Active plots",current.active_plots.length],["Workload revision",current.workload_revision],["Lifecycle",typeof current.lifecycle==="string"?current.lifecycle:Object.keys(current.lifecycle)[0]],["Durable Parts",current.admitted_parts],["Current hosts",current.current_hosts.length],["Physical Hosts","Not evidenced"]]);
  sharedFace.boundedArtifacts("body-workbench-plots",current.active_plots.map(plot=>{const identity=`plot/${plot.checked_plot_id}`,reviewed=workbench.reviewed_plots.find(candidate=>candidate.checked_plot_id===plot.checked_plot_id),remove=state.snapshot.face.actions.find(action=>action.target===identity&&action.intent==="conduit.intent/remove-plot@1"),availability=remove&&actionAvailability(remove),explanation=runtimeAwake?"Lull the runtime Wake before changing the durable workload.":availability?.explanation;return {title:reviewed?.label??plot.checked_plot_id,details:explanation?[explanation]:[],actions:remove?[{label:remove.label,run:()=>dispatchBodyWorkload(remove),annotate:button=>{button.disabled=runtimeAwake||!availability.available;if(explanation)button.title=explanation;}}]:[],definitions:[["Source document",plot.source_document_id],["Checked plot",plot.checked_plot_id]],disclosureLabel:"Exact active plot identity"};}));
  const active=new Set(current.active_plots.map(plot=>plot.checked_plot_id)),query=state.formQuery.trim().toLocaleLowerCase(),allAvailable=workbench.reviewed_plots.filter(plot=>!active.has(plot.checked_plot_id)),available=allAvailable.filter(plot=>!query||`${plot.label} ${plot.source_document_id}`.toLocaleLowerCase().includes(query)),availableRoot=document.querySelector("#body-workbench-available");availableRoot.hidden=false;
  document.querySelector("#body-plot-results-status").textContent=query?`${available.length} of ${allAvailable.length} reviewed plots match Library search`:`${allAvailable.length} reviewed plots available`;
  sharedFace.boundedArtifacts("body-workbench-available",available.map(plot=>{const identity=`plot/${plot.checked_plot_id}`,add=state.snapshot.face.actions.find(action=>action.target===identity&&action.intent==="conduit.intent/add-plot@1"),availability=add&&actionAvailability(add),explanation=runtimeAwake?"Lull the runtime Wake before changing the durable workload.":availability?.explanation;return {title:plot.label,details:[explanation??"Reviewed and ready for this body workload."],actions:add?[{label:add.label,run:()=>dispatchBodyWorkload(add),annotate:button=>{button.disabled=runtimeAwake||!availability.available;if(explanation)button.title=explanation;}}]:[],definitions:[["Source document",plot.source_document_id],["Checked plot",plot.checked_plot_id]],disclosureLabel:"Exact reviewed plot identity"};}));
  const planningHosts=planning?.current_hosts?.map(host=>`${host.host_id} · ${host.boot_id}`).join(", ");presentDefinitions("body-workbench-exact",[["Body",current.body_id],["Workload revision",current.workload_revision],["Active plots",current.active_plots.length],["Evidence revision",current.evidence_revision],["Wake",planning?.wake_id],["Current body Plan",planning?.current_plan_id],["Planning lifecycle",planning?.lifecycle],["Selected hosts",planningHosts],["Historical Plans",planning?.historical_plan_ids?.join(", ")]]);
  sharedFace.boundedArtifacts("body-history",history.entries.map(entry=>({title:entry.title,details:[entry.narrative],actions:[],disclosureLabel:"Exact evidence",exactValue:JSON.stringify(entry.exact),language:"json"})));
  sharedFace.boundedArtifacts("body-linear",history.entries.map((entry,index)=>({title:`Evidence ${index+1}`,details:[],actions:[],exactValue:entry.linear,disclosureLabel:"BODY / SIGNS evidence"})));
}

async function requestMaskMode(mode){
  const planning=state.snapshot.body_planning;
  if(!planning)throw new Error("Body planning is unavailable");
  const response=await fetch(apiUrl("mask-topology"),{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify({face_id:state.snapshot.face.identity,face_revision:state.snapshot.face.revision,basis_plan_id:planning.current_plan_id,mode})});
  if(!response.ok)throw new Error(await response.text()||`Mask topology HTTP ${response.status}`);
  render(requireSnapshot(await response.json()));
}

function renderMaskTopology(){
  const root=document.querySelector("#mask-topology"),topology=state.snapshot.mask_topology;root.hidden=!topology;if(!topology)return;
  const chainSubjects=topology.subjects.filter(subject=>subject.role==="Manifestation");
  document.querySelector("#mask-topology-status").textContent=`${chainSubjects.length} admitted chain${chainSubjects.length===1?"":"s"} · Body Plan ${state.snapshot.body_planning.current_plan_id}`;
  const topologyRoot=topology.subjects.find(subject=>subject.role==="Plan"&&subject.identity.startsWith("mask-topology/"));
  sharedFace.boundedArtifacts("mask-topology-chains",chainSubjects.map((subject,index)=>{const stages=topology.relationships.filter(relation=>relation.source===subject.identity&&relation.kind==="Contains").map(relation=>topology.subjects.find(candidate=>candidate.identity===relation.target)).filter(Boolean);const facts=stages.flatMap(stage=>topology.properties.filter(property=>property.subject===stage.identity).map(property=>`${property.name}=${propertyText(property.value)}`));const speech=stages.some(stage=>topology.properties.some(property=>property.subject===stage.identity&&property.name==="implementation"&&String(propertyText(property.value)).includes("test-speech")));const actions=topology.actions.filter(action=>action.target===subject.identity||(index===0&&action.target===topologyRoot?.identity)).map(action=>{const availability=actionAvailability(action);return {label:action.name,run:()=>{if(!availability.available)return;const operation=action.intent.match(/mask-topology-([^@]+)/)?.[1];let mode="graphical-and-speech";if(operation==="remove"||operation==="replace")mode=speech?"graphical":"speech";else if(operation==="toggle-parallel")mode=chainSubjects.length>1?"graphical":"graphical-and-speech";return requestMaskMode(mode).catch(error=>{document.querySelector("#mask-topology-status").textContent=`Refused: ${error.message}`;});},annotate:button=>{button.disabled=!availability.available;if(availability.explanation)button.title=availability.explanation;}};});return {title:subject.name,details:stages.map((stage,stageIndex)=>`${stageIndex+1}. ${stage.name}`),actions,definitions:[["Manifestation",topology.properties.find(property=>property.subject===subject.identity&&property.name==="manifestation")?.value?.Identity],["Stages",stages.length]],disclosureLabel:"Exact Mask Plan truth",exactValue:facts.join("\n")};}));
}

function render(snapshot){
  // Navigation and polling responses can arrive out of order. Never replace
  // newer interaction truth (and its live controls) with a delayed response.
  if(snapshotOrder(snapshot,state.snapshot)<0)return;
  const entering=state.snapshot===null,previousBody=state.snapshot?.face.basis.body_id;state.snapshot=snapshot;state.projected=projectCurrent(snapshot);const p=snapshot.face,b=p.basis,renderer=snapshot.renderer,manifestation=renderer.manifestation,cursor=snapshot.navigation?.cursor;if(entering&&!cursor)state.lens=({World:"world",Intent:"plot",Realization:"plan"})[snapshot.entrance.layer]??state.lens;if(cursor)state.lens=lensForCursor(cursor);document.body.dataset.lens=state.lens;document.body.dataset.place=cursor?.place??"Canonical";document.body.dataset.aspect=cursor?.aspect??"Canonical";document.body.dataset.depth=cursor?.depth??"Canonical";
  document.body.dataset.embodied=String(b.body_id!==null);
  if(previousBody===null&&b.body_id!==null){document.body.dataset.paletteOpen="false";document.querySelector("#toggle-palette").setAttribute("aria-expanded","false");}
  const unbodied=b.body_id===null,atEntrance=cursor?.place==="Entrance",authoring=Boolean(snapshot.authoring);if(entering&&unbodied){document.body.dataset.paletteOpen="true";document.querySelector("#toggle-palette").setAttribute("aria-expanded","true");}document.querySelector("#plot-palette").hidden=(!atEntrance&&!snapshot.body_workbench);document.querySelector("#gear-palette").hidden=!authoring||atEntrance;renderNavigationControls();document.querySelector("#lens-label").textContent=cursor?`${cursor.place.toUpperCase()} · ${cursor.aspect.toUpperCase()}`:`${state.lens.toUpperCase()} LENS`;document.querySelector("#canvas-title").textContent=cursor?.place==="Entrance"&&!authoring?"Entrance choices":cursor?.place==="Body"?"Body topology":"Program structure";
  makerWorkbench?.render(snapshot);
  presentStatus(`Face revision ${p.revision} · content ${p.identity} · Manifestation ${manifestation.lifecycle} · ${snapshot.authoring?"canonical authoring":"read-only"}`);
  document.querySelector("#run-summary").textContent=`Manifestation ${manifestation.lifecycle} · ${b.plan_id===null?"not planned":"Plan ready"} · ${b.active_play_id===null?"not playing":"Play active"}`;
  document.querySelector("#ordinary-summary").textContent=subjects("Info").flatMap(subject=>texts(subject.identity)).join(" · ");
  const lossAction=p.actions.find(action=>action.intent==="conduit.intent/observe-line-loss@1"),frontDoorActions=[{label:"Plan current plot",disabled:b.body_id===null||b.plan_id!==null,run:()=>dispatchFrontDoorAction("Plan"),annotate:button=>button.id="plan-plot"},{label:"Play current plan",disabled:b.body_id===null||b.plan_id===null||b.active_play_id!==null,run:()=>dispatchFrontDoorAction("Play"),annotate:button=>button.id="play-plan"},...(lossAction?[{label:"Observe browser loss",disabled:lossAction.availability!=="Available",run:()=>observeTextLabLoss().catch(error=>presentSharedStatus("front-door-feedback",`Text Lab loss failed: ${error.message}`,"failed-evidence")),annotate:button=>button.id="text-lab-loss"}]:[])];presentActions("front-door-controls",frontDoorActions);
  presentDefinitions("plot-facts",[["Body",b.body_id],["Wake",b.wake_id],["Source document",b.source_document_id],["Checked plot",b.checked_plot_id]]);
  const basis=authoringBasis(snapshot.authoring);
  if(state.authoringBasis!==basis){state.authoringBasis=basis;state.cordSource=null;state.cordCandidates=null;state.cordBasis=null;state.rerouteCord=null;state.cordQuerySequence=(state.cordQuerySequence??0)+1;}
  if(snapshot.authoring&&state.cordBasis===basis)snapshot.authoring.connection_candidates=state.cordCandidates;
  const navigationSubjects=state.projected.subjects;sharedFace.boundedChoiceList("subjects","Plot graph subjects",navigationSubjects.map(subject=>({identity:subject.identity,text:`${subject.role}: ${subject.name}`,run:()=>select(subject.identity),annotate:control=>{control.dataset.subject=subject.identity;control.dataset.role=subject.role;}})),cursor?.focus??snapshot.interaction.selected_subject??snapshot.entrance.selected_subject);renderPlotPalette();renderGearPalette();renderParts();renderFlow(snapshot,{noticeTarget:document.querySelector("#flow-notices"),onSelect:identity=>select(identity,{reveal:true}),onWorkspaceChange:workspaceChanged,onConnectStart:id=>beginCord(semanticIdentity(id),id),onConnect:(source,sink)=>authoringEdit("connect-ports",semanticIdentity(source),{secondary:semanticIdentity(sink)}).catch(error=>presentStatus(error.message,"refused-evidence")),onClear:()=>snapshot.navigation?dispatchNavigation({kind:"focus",subject:snapshot.navigation.navigation.places.find(place=>place.place===cursor.place).root_subject}):dispatchInteraction({kind:"clear"}),lens:state.lens});renderStructuredNavigator();
  const placements=renderer.plan.fragments.flatMap(fragment=>fragment.placements);const placement=placements.find(item=>item.placement_id===manifestation.placement_id);const connections=[...new Map(renderer.plan.fragments.flatMap(fragment=>fragment.connections).map(connection=>[connection.connection_id,connection])).values()];
  presentDefinitions("plan-facts",[["Expanded Plot",b.expanded_plot_id],["Source Plan",b.plan_id],["Renderer Front",placement?.kind_id],["Renderer Plan",manifestation.plan_id],["Renderer Play",manifestation.active_play_id],["Manifestation",manifestation.manifestation_id],["Lifecycle",manifestation.lifecycle],["Placement",placement?.placement_id],["Host",placement?.host_id],["Boot",placement?.boot_id],["Implementation",placement?.implementation_id],["Artifact",placement?.artifact_id],["Execution profile",placement?.execution_profile_id],["Offer generation",placement?.offer_generation],["Limits",placement?`active=${placement.limits.max_active_instances} queue-items=${placement.limits.max_queue_items} queue-bytes=${placement.limits.max_queue_bytes}`:undefined]]);sharedFace.boundedEvidence("realizations","Realization evidence",[...placements.flatMap(item=>[`${item.gear_id} · host ${item.host_id} · boot ${item.boot_id} · implementation ${item.implementation_id} · artifact ${item.artifact_id}`,...item.inputs.concat(item.outputs).map(port=>`Port ${port.port_id} · ${port.direction} · Info ${port.value_kind} · ${port.temporal}`),...item.resources.map(resource=>`Resource ${resource.pool_id} · class ${resource.class_id} · units ${resource.units}`),...item.host_calls.map(operation=>`Base ${operation.contract_id} · target ${operation.target_kind??"not present"} · in-flight ${operation.maximum_in_flight} · input-bytes ${operation.maximum_input_bytes} · output-bytes ${operation.maximum_output_bytes}`)]),...connections.map(connection=>{const line=connection.selected_line,binding=line?.binding;return `Cord ${connection.connection_id} · ${connection.source_port_id} -> ${connection.sink_port_id} · Info ${connection.value_kind} · Line ${line?.line_id??"not present"} · base ${binding?.base??"not present"} · binding ${binding?.binding_id??"not present"} · base-instance ${binding?.base_instance_id??"not present"}`;})]);
  presentDefinitions("play-facts",[["Active play",b.active_play_id],["Plan",b.plan_id]]);sharedFace.boundedEvidence("sign","Sign evidence",[...subjects("Sign").map(subject=>subject.name),...manifestation.signs.map(sign=>`Renderer ${sign.sign_id} · ${sign.lifecycle}`)]);
  presentDefinitions("interaction-facts",[["Interaction revision",snapshot.interaction.revision],["Request",snapshot.interaction.last_request_id],["Disposition",snapshot.interaction.last_disposition],["Interaction Plan",snapshot.interaction.interaction_plan_id],["Interaction Play",snapshot.interaction.interaction_play_id]]);
  renderBodyWorkbench(snapshot.body_workbench);renderMaskTopology();renderTemporalContext();const diagnosticLines=subjects("Diagnostic").flatMap(subject=>texts(subject.identity));
  sharedFace.boundedEvidence("diagnostics","Checked diagnostic",diagnosticLines);document.querySelector("#diagnostic-summary").textContent=diagnosticLines.length?`${diagnosticLines.length} checked diagnostic`:"No checked diagnostics";renderCards();sharedFace.boundedEvidence("topology","Observed topology",subjects().filter(subject=>["Plot","Body","Part","Candidate","Host","Capability","Line"].includes(subject.role)).flatMap(subject=>[`${subject.role}: ${subject.name}`,...texts(subject.identity)]));sharedFace.boundedEvidence("linear","Linear face",state.projected.text.map(item=>item.text));displaySelection(cursor?.focus??snapshot.interaction.selected_subject??snapshot.entrance.selected_subject);
}

let pendingSnapshotLoad=null;
function load(){if(pendingSnapshotLoad)return pendingSnapshotLoad;pendingSnapshotLoad=loadSnapshot().finally(()=>{pendingSnapshotLoad=null;});return pendingSnapshotLoad;}
async function loadSnapshot(){try{const snapshot=requireSnapshot(await face.snapshot());if(state.snapshotLoadFailed){state.snapshotLoadFailed=false;presentStatus("Connection restored.","success-status");}if(snapshotOrder(snapshot,state.snapshot)<=0)return;render(snapshot);}catch(error){state.snapshotLoadFailed=true;presentStatus(state.snapshot?`Renderer disconnected; retained revision ${state.snapshot.revision}`:`Snapshot unavailable: ${error.message}`,"failure-status");}}
async function observeTextLabLoss(){const button=document.querySelector("#text-lab-loss");button.disabled=true;presentSharedStatus("front-door-feedback","Running the exact split Text Lab until browser loss…","warning-status");const {base}=await fetch(apiUrl("text-lab-base"),{cache:"no-store"}).then(response=>response.json());if(!admittedRuntimeBytes)throw new Error("admitted browser runtime unavailable");const openLine=()=>new BrowserWebSocketLine({url:base,maximumMessageBytes:1024,maximumBufferedBytes:4096}).open(),forward=await openLine(),runtime=await instantiateTextLabLive(admittedRuntimeBytes,base);let injected=false,failure=null;try{await runTextLabLive(runtime,forward,openLine,async({deliveredValues,returned})=>{if(!injected&&deliveredValues===2){injected=true;void returned.close(4001,"injected-return-line-loss");}});}catch(error){failure=error;}if(!injected||!failure?.message.includes("CND-WS-S4-007"))throw new Error("Text Lab loss did not remain an exact transport failure");presentSharedStatus("front-door-feedback","Browser loss observed; awaiting the native causal receipt.");}
async function inspectBodyInvitation(){
  const response=await fetch(apiUrl("body-admission"),{cache:"no-store"});
  if(response.status===404)return;
  if(!response.ok)throw new Error(`Body admission HTTP ${response.status}`);
  const invitation=await response.json();if(typeof invitation.url!=="string"||invitation.url.length===0||invitation.url.length>2048)throw new Error("Body invitation is malformed");state.bodyInvitation=invitation.url;
  const retained=retainedCredentialForCurrentBody(),button=document.querySelector("#join-body");button.textContent=retained?"Return this host":"Join this body";
  document.querySelector("#body-membership-invitation").hidden=false;document.querySelector("#body-membership-status").textContent=retained?"This durable browser Host belongs to the body and can explicitly return with a fresh Boot.":"This browser is not a member. Joining requires your explicit action.";
}
async function adoptBodyMembershipEvidence(evidence){const response=await fetch(apiUrl("body-membership-evidence"),{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(evidence)});if(!response.ok)throw new Error(`Body membership evidence HTTP ${response.status}`);render(requireSnapshot(await response.json()));}
async function adoptBodyHostOfferEvidence(evidence){await state.bodyMembershipEvidenceAdoption;const response=await fetch(apiUrl("body-host-offer-evidence"),{method:"POST",headers:{"content-type":"application/json"},body:JSON.stringify(evidence)});if(!response.ok)throw new Error(`Body Host offer evidence HTTP ${response.status}`);render(requireSnapshot(await response.json()));}
function retainedCredentialForCurrentBody(){const retained=state.retainedMembershipCredential;return retained?.schema===membershipStorageSchema&&retained.body_id===state.snapshot?.body_workbench?.body_id&&typeof retained.credential==="object"&&retained.credential!==null?retained.credential:null;}
async function retainMembershipCredential(credential,pendingReturn){const document={schema:membershipStorageSchema,body_id:credential.body_id,credential,pendingReturn};await admittedApplicationStorage.writeJson(membershipStorageKey,document);state.retainedMembershipCredential=document;}
async function joinCurrentBody(){
  const url=state.bodyInvitation;if(!url)throw new Error("Body invitation is unavailable");
  if(!admittedRuntimeBytes)throw new Error("admitted browser runtime unavailable");
  const button=document.querySelector("#join-body"),retainedCredential=retainedCredentialForCurrentBody();button.disabled=true;state.bodyMembershipInterrupted=false;state.bodyMembershipReturningFreshBoot=retainedCredential!==null;document.querySelector("#body-membership-status").textContent=retainedCredential?"Requesting explicit return with a fresh browser Boot…":"Requesting explicit Body admission…";
  try{window.__patchbayMembership=await joinBrowserBody({bodyUrl:url,wasmBytes:admittedRuntimeBytes,expectedBodyId:state.snapshot.body_workbench.body_id,retainedCredential,retainedReturn:retainedCredential===null?null:state.retainedMembershipCredential?.pendingReturn??null,onCredential:retainMembershipCredential,onBiographyEvidence:evidence=>{state.bodyMembershipEvidenceAdoption=adoptBodyMembershipEvidence(evidence);void state.bodyMembershipEvidenceAdoption.catch(error=>{if(window.__patchbayMembership?.state()!=="offline")document.querySelector("#body-membership-status").textContent=`Browser admitted, but Patchbay refused its biography: ${error.message}`;});},onOfferEvidence:evidence=>{void adoptBodyHostOfferEvidence(evidence).catch(error=>{if(window.__patchbayMembership?.state()!=="offline")document.querySelector("#body-membership-status").textContent=`Browser admitted, but Patchbay refused its offer evidence: ${error.message}`;});},onState:membership=>{const status=document.querySelector("#body-membership-status");status.textContent=`Browser membership: ${membership}`;if(membership==="reconnecting"){state.bodyMembershipInterrupted=true;status.textContent="Browser presence lost. Attempting one bounded return for this same Boot.";}if(membership==="returning"){state.bodyMembershipInterrupted=true;status.textContent="Proving continuity for this same browser Host and Boot…";}if(membership==="returning-fresh-boot"){state.bodyMembershipInterrupted=true;status.textContent="Proving this durable browser Host has returned with a fresh Boot…";}if(membership==="leaving")status.textContent="Recording this browser Host as unavailable before disconnecting…";if(membership==="admitted"){button.hidden=true;document.querySelector("#disconnect-body").hidden=false;if(state.bodyMembershipInterrupted)status.textContent=state.bodyMembershipReturningFreshBoot?"Browser Host returned with a fresh current Boot.":"Browser presence returned for the same current Boot.";}if(membership.startsWith("refused:")){button.hidden=false;button.disabled=membership==="refused:wrong-body";document.querySelector("#disconnect-body").hidden=true;if(membership==="refused:wrong-body")status.textContent="Invitation refused: it belongs to a different Body than the evidence open here.";}if(membership==="offline"){button.hidden=false;button.disabled=false;button.textContent="Return this host";document.querySelector("#disconnect-body").hidden=true;status.textContent="Browser presence disconnected. Durable body membership was not revoked.";}renderBrowserMembershipTruth();load();}});renderBrowserMembershipTruth();}catch(error){button.disabled=false;document.querySelector("#body-membership-status").textContent=`Body admission refused: ${error.message}`;throw error;}
}
function renderBrowserMembershipTruth(){const membership=window.__patchbayMembership;if(!membership)return;const credential=membership.membershipCredential();presentDefinitions("body-membership-facts",[["Body",credential?.body_id],["Part",credential?.part_id],["Membership credential",credential?.credential_id],["Host",membership.hostId],["Boot",membership.bootId],["Membership",membership.state()],["Presence",membership.presenceState()]]);const advertisement=membership.advertisement,available=membership.presenceState()==="available",evidence=state.snapshot?.body_host_offer_evidence;document.querySelector("#body-offers-title").hidden=false;presentDefinitions("body-membership-offers",[["Offer availability",available?"Available from current presence":"Unavailable · retained advertisement only"],["Adopted evidence",evidence?`${evidence.proof_class} · display or diagnostic only`:"none · not current"],["Observation Sign",evidence?.observation_sign_id],["Freshness sequence",evidence?.freshness_sequence],["Profile",advertisement.profile],["Offer generation",advertisement.offer_generation],["Capabilities",advertisement.capabilities.map(offer=>offer.capability_id).join(", ")||"none"],["Planner profiles",advertisement.planner_capabilities.map(offer=>offer.profile_id).join(", ")||"none"],["Resource pools",advertisement.resources.map(offer=>offer.pool_id).join(", ")||"none"]]);renderBrowserCapabilityTruth();renderBrowserResourceTruth();renderBrowserPlannerTruth();}
function renderBrowserCapabilityTruth(){const membership=window.__patchbayMembership,inspector=document.querySelector("#body-capability-inspector"),select=document.querySelector("#body-capability-select"),offers=membership?.advertisement.capabilities??[];inspector.hidden=offers.length===0;if(!offers.length){presentDefinitions("body-capability-facts",[]);return;}const selected=offers.some(offer=>offer.capability_id===select.value)?select.value:offers[0].capability_id;if(select.options.length!==offers.length||offers.some((offer,index)=>select.options[index]?.value!==offer.capability_id)){select.replaceChildren(...offers.map(offer=>{const option=document.createElement("option");option.value=offer.capability_id;option.textContent=`${offer.kind_id} · ${offer.capability_id}`;return option;}));}select.value=selected;const offer=offers.find(candidate=>candidate.capability_id===select.value),ports=offer.inputs.concat(offer.outputs).map(port=>`${port.direction} ${port.port_id}: ${port.value_kind} · ${typeof port.temporal==="string"?port.temporal:JSON.stringify(port.temporal)}`).join(", ")||"none";presentDefinitions("body-capability-facts",[["Capability",offer.capability_id],["Semantic kind",`${offer.kind_id} @ ${offer.kind_contract_revision}`],["Implementation",offer.implementation_id],["Artifact",offer.artifact_id],["Execution profile",offer.execution_profile_id],["Typed ports",ports],["Limits",`active=${offer.limits.max_active_instances} queue-items=${offer.limits.max_queue_items} queue-bytes=${offer.limits.max_queue_bytes}`],["Resource needs",offer.resource_requirements.map(requirement=>`${requirement.class_id} × ${requirement.units}`).join(", ")||"none"],["Host Call needs",offer.host_calls.map(requirement=>`${requirement.contract_id} · in-flight=${requirement.maximum_in_flight} input-bytes=${requirement.maximum_input_bytes} output-bytes=${requirement.maximum_output_bytes}`).join(", ")||"none"],["Authority requirements",offer.authority_requirements.map(requirement=>`${requirement.contract_id} · ${requirement.subject_kind}`).join(", ")||"none"]]);}
function populateOfferSelect(select,offers,id,label){const selected=offers.some(offer=>id(offer)===select.value)?select.value:id(offers[0]);if(select.options.length!==offers.length||offers.some((offer,index)=>select.options[index]?.value!==id(offer))){select.replaceChildren(...offers.map(offer=>{const option=document.createElement("option");option.value=id(offer);option.textContent=label(offer);return option;}));}select.value=selected;return offers.find(offer=>id(offer)===selected);}
function renderBrowserResourceTruth(){const resources=window.__patchbayMembership?.advertisement.resources??[],inspector=document.querySelector("#body-resource-inspector"),select=document.querySelector("#body-resource-select");inspector.hidden=resources.length===0;if(!resources.length){presentDefinitions("body-resource-facts",[]);return;}const offer=populateOfferSelect(select,resources,item=>item.pool_id,item=>`${item.class_id} · ${item.pool_id}`);presentDefinitions("body-resource-facts",[["Resource pool",offer.pool_id],["Resource class",offer.class_id],["Advertised capacity",`${offer.capacity_units} units`],["Reservation","none · advertisement only"],["Current utilization","not reported by this advertisement"]]);}
function renderBrowserPlannerTruth(){const profiles=window.__patchbayMembership?.advertisement.planner_capabilities??[],inspector=document.querySelector("#body-planner-inspector"),select=document.querySelector("#body-planner-select");inspector.hidden=profiles.length===0;if(!profiles.length){presentDefinitions("body-planner-facts",[]);return;}const offer=populateOfferSelect(select,profiles,item=>item.profile_id,item=>item.profile_id),limits=offer.limits;presentDefinitions("body-planner-facts",[["Planner profile",offer.profile_id],["Host advertisements",limits.maximum_host_advertisements],["Gears",limits.maximum_gears],["Connections",limits.maximum_connections],["Authority grants",limits.maximum_authority_grants],["Protected resource grants",limits.maximum_protected_resource_grants],["Line offers",limits.maximum_line_offers],["Planner selection","none · advertisement only"]]);}
function disconnectCurrentBody(){const membership=window.__patchbayMembership;if(!membership)throw new Error("current browser Body membership is unavailable");membership.close();}
export async function startApplication(context){admittedRuntimeBytes=context.bytes("runtime");admittedApplicationStorage=context.storage;configureFlowStorage(context.storage);state.retainedMembershipCredential=await context.storage.readJson(membershipStorageKey);
makerWorkbench=installPlotWorkbench({bytes:admittedRuntimeBytes,
  saved:basis=>authoringQuery("saved-source",{source_document_id:basis.source_document_id,checked_plot_id:basis.checked_plot_id}),
  open:openPlot,invoke:dispatchSemanticAction,navigate:dispatchNavigation,inspect:identity=>select(identity,{reveal:true})});
document.querySelector("#inspector").append(document.querySelector("#deep-inspection"));presentStatus("Loading bounded snapshot…");presentSharedStatus("front-door-feedback","World truth is current; planning is explicit.");document.body.dataset.lens=state.lens;load().then(()=>{inspectBodyInvitation();fitFlow();}).catch(error=>{presentStatus(`Browser Host admission unavailable: ${error.message}`,"failure-status");});window.addEventListener("online",load);window.setInterval(load,250);window.patchbayReload=load;
// Local appearance only: selecting a checked built-in Look does not dispatch
// a Face action or change the semantic cursor, graph, or execution state.
const lookPicker=document.querySelector("#application-look");
lookPicker.onchange=()=>{
  if([...lookPicker.options].some(option=>option.value===lookPicker.value)) {
    document.body.dataset.applicationLook=lookPicker.value;
    // Typography changes the preceding toolbar widths too. Keep the active
    // native control visible in its narrow horizontal scroll region.
    if(document.activeElement===lookPicker)
      lookPicker.scrollIntoView({block:"nearest",inline:"nearest"});
  }
};
document.querySelector("#zoom-in").onclick=()=>zoomFlow(1.2);document.querySelector("#zoom-out").onclick=()=>zoomFlow(1/1.2);document.querySelector("#pan-right").onclick=()=>panFlow(40,0);document.querySelector("#arrange").onclick=()=>arrangeFlow();document.querySelector("#theme").onclick=event=>{const active=document.body.dataset.conduitContrast!=="high";if(active)document.body.dataset.conduitContrast="high";else delete document.body.dataset.conduitContrast;event.currentTarget.setAttribute("aria-pressed",String(active));event.currentTarget.textContent=active?"Standard contrast":"High contrast";};document.querySelector("#toggle-linear").onclick=()=>{const semantic=state.snapshot.face.actions.find(candidate=>candidate.intent==="conduit.intent/toggle-linear-view@1");if(semantic)return dispatchSemanticAction(semantic);};
document.querySelector("#fit-flow").onclick=()=>fitFlow();window.patchbayFlowViewport=flowViewport;window.patchbayFlowStorageSettled=flowStorageSettled;
document.querySelector("#center-flow").onclick=()=>focusFlow(state.selected);
document.querySelector("#body-workbench-action").onclick=()=>dispatchFrontDoorAction(document.querySelector("#body-workbench-action").dataset.semanticAction);
document.querySelector("#body-summary").onclick=async()=>{if(state.snapshot.navigation){await dispatchNavigation({kind:"enter",place:"Body"});await dispatchNavigation({kind:"show",aspect:"Structure"});}state.inspectorOpen=true;document.body.dataset.inspectorOpen="true";document.querySelector("#toggle-inspector").setAttribute("aria-expanded","true");const body=document.querySelector("#body-inspect");body.scrollIntoView({block:"start"});document.querySelector(body.hidden?"#inspect-title":"#body-workbench-title").focus({preventScroll:true});};
document.querySelector("#deep-inspection > summary").onclick=()=>{const cursor=state.snapshot.navigation?.cursor;if(!cursor)return;if(document.querySelector("#deep-inspection").open&&cursor.depth==="Exact")return dispatchNavigation({kind:"back"});if(!document.querySelector("#deep-inspection").open&&cursor.focus&&cursor.depth!=="Exact")return dispatchNavigation({kind:"disclose",depth:"Exact"});};
document.querySelector("#save-body-evidence").onclick=()=>saveBodyEvidence();
document.querySelector("#join-body").onclick=()=>joinCurrentBody();
document.querySelector("#disconnect-body").onclick=()=>disconnectCurrentBody();
document.querySelector("#body-capability-select").onchange=()=>renderBrowserCapabilityTruth();
document.querySelector("#body-resource-select").onchange=()=>renderBrowserResourceTruth();
document.querySelector("#body-planner-select").onchange=()=>renderBrowserPlannerTruth();
window.addEventListener("beforeunload",event=>{if(!hasUnsavedBodyEvidence())return;event.preventDefault();event.returnValue="";});
document.querySelector("#clear-selection").onclick=()=>{const navigation=state.snapshot.navigation,current=navigation?.navigation.places.find(place=>place.place===navigation.cursor.place);return navigation?dispatchNavigation({kind:"focus",subject:current.root_subject}):dispatchInteraction({kind:"clear"});};
document.querySelector("#library-query").oninput=event=>{state.formQuery=event.currentTarget.value;state.gearQuery=event.currentTarget.value;renderPlotPalette();renderGearPalette();if(state.snapshot.body_workbench)renderBodyWorkbench(state.snapshot.body_workbench);};document.querySelector("#library-query").addEventListener("keydown",movePlotFocus);document.querySelector("#plot-results").addEventListener("keydown",movePlotFocus);
const furnitureSurface={palette:"palette",inspector:"inspector"};
function focusSurface(name){const surface=document.querySelector(`#${furnitureSurface[name]}`),candidate=[...(surface?.querySelectorAll('button:not([disabled]),a[href],summary,input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex="0"]')??[])].find(item=>!item.hidden&&item.getClientRects().length);candidate?.focus();}
async function withFurnitureTransition(name,transition,settle=()=>{}){const surface=document.querySelector(`#${furnitureSurface[name]}`),controls=[...surface.querySelectorAll("button")].filter(control=>control!==document.activeElement);surface.setAttribute("aria-busy","true");for(const control of controls)control.disabled=true;try{return await transition();}finally{surface.removeAttribute("aria-busy");for(const control of controls)control.disabled=false;settle();}}
async function dismissFurnitureSurface(name){
  if(name==="inspector"){if(state.inspectorTransition)await state.inspectorTransition;const returnFromDetail=state.inspectorDepth;state.inspectorOpen=false;state.inspectorDepth=false;displaySelection(state.selected);if(returnFromDetail&&["Detail","Exact"].includes(state.snapshot.navigation?.cursor.depth))await dispatchNavigation({kind:"back"});}
  else document.body.dataset[`${name}Open`]="false";
  const launcher=document.querySelector(`#toggle-${name}`);launcher.setAttribute("aria-expanded","false");launcher.focus();
}
const furniture=sharedFace.furniture([
  {name:"palette",slot:"palette-furniture",selector:"#palette",title:"Library",dock:"left",onDismiss:()=>dismissFurnitureSurface("palette")},
  {name:"inspector",slot:"inspector-furniture",selector:"#inspector",title:"Inspect",dock:"right",onDismiss:()=>dismissFurnitureSurface("inspector")},
]);
async function toggleDrawer(name){const key=`${name}Open`,next=document.body.dataset[key]!=="true";document.body.dataset[key]=String(next);const launcher=document.querySelector(`#toggle-${name}`);launcher.setAttribute("aria-expanded",String(next));if(next){furniture.restore(name);focusSurface(name);}else launcher.focus();}
document.querySelector("#cancel-gear-construction").onclick=cancelPalettePlacement;
document.querySelector("#toggle-palette").onclick=async event=>{event.stopPropagation();if(document.body.dataset.paletteOpen!=="true"&&state.inspectorOpen)await dismissFurnitureSurface("inspector");return toggleDrawer("palette");};
document.querySelector("#toggle-inspector").onclick=async event=>{event.stopPropagation();const opening=document.body.dataset.truthOpen==="true"||document.body.dataset.inspectorOpen!=="true";if(opening){document.body.dataset.paletteOpen="false";document.querySelector("#toggle-palette").setAttribute("aria-expanded","false");state.inspectorOpen=true;state.inspectorDepth=state.inspectorDepth||Boolean(state.snapshot.navigation?.cursor.focus);displaySelection(state.selected);furniture.restore("inspector");focusSurface("inspector");state.inspectorTransition=withFurnitureTransition("inspector",async()=>{await closeSubordinateSurfaces("inspector");if(state.snapshot.navigation?.cursor.focus&&state.snapshot.navigation.cursor.depth!=="Detail")await dispatchNavigation({kind:"disclose",depth:"Detail"});displaySelection(state.selected);},()=>focusSurface("inspector"));try{await state.inspectorTransition;}finally{state.inspectorTransition=null;}}else await dismissFurnitureSurface("inspector");};
for(const selector of ["#palette","#inspector"]){document.querySelector(selector).addEventListener("click",event=>event.stopPropagation());}
document.addEventListener("keydown",event=>{
  if(event.key!=="Escape"||event.defaultPrevented||event.isComposing)return;
  // Body inspection can coexist with Library. Dismiss the surface receiving
  // the key before falling back to the open contextual inspector.
  const focused=Object.keys(furnitureSurface).find(name=>
    document.body.dataset[`${name}Open`]==="true"&&
    document.querySelector(`#${furnitureSurface[name]}`).contains(event.target));
  const name=focused??(state.inspectorOpen?"inspector":document.body.dataset.paletteOpen==="true"?"palette":null);
  if(name){event.preventDefault();dismissFurnitureSurface(name);}
});
document.body.dataset.paletteOpen="false";document.body.dataset.inspectorOpen="false";
document.querySelector("#patchbay-root").removeAttribute("inert");document.body.dataset.applicationReady="true";
}
