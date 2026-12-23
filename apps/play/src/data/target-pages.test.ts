import { expect, test } from "bun:test";
import {
  playerCastOfferSchema, playerTargetPageSchema, playerTargetPageRequestSchema, playerTargetKey,
  type PlayerSnapshot, type PlayerTarget, type PlayerTargetPage,
} from "@spellwake/application-contracts";
import { backCast, beginCast, castTargets, chooseCastTarget, finishCastGroup, mapCastOffers, type CastDraft } from "../match/cast-draft";
import { expandTargetPage, readContinuations } from "../match/target-pages";
import { localDevelopmentOrigin } from "../match/table-panels";

test("the developer surface is local even on a development server", () => {
  for (const host of ["localhost", "127.0.0.1", "[::1]"])
    expect(localDevelopmentOrigin("http://" + host + ":6204")).toBe(true);
  for (const origin of ["https://localhost.example", "https://dev.example", "http://192.168.1.4", "file:///tmp", ""])
    expect(localDevelopmentOrigin(origin)).toBe(false);
});

function example() {
  const targets: PlayerTarget[] = Array.from({length:33}, (_,i) => ({kind:"object",handle:"card-"+i}));
  const rows = targets.flatMap(a => targets.filter(b => b !== a).map(b => [[a,b]]));
  const pages = [];
  for (let offset=0;offset<rows.length;offset+=79)
    pages.push({plans:rows.slice(offset,offset+79),cursor: offset+79 < rows.length ?
      {picks:[[]],slot:0,next:pages.length+1,triedEnd:false} : null});
  return {
    basis:{gameId:"f4444444-4444-4444-8444-444444444444",contextId:"f5555555-5555-4555-8555-555555555555",epoch:"0",revision:"4"},
    viewerSeatId:"f6666666-6666-4666-8666-666666666666",
    offer:{source:"source",useSlotTargets:true,targetPlans:pages[0]!.plans,targetQuery:0},
    pages,targets,
  };
}

// Set SPELLWAKE_DYNAMIC_PAGE_OUTPUT to the matching service test export
// to run this same independent oracle against the real issued handles.
async function fixture() {
  const path=process.env.SPELLWAKE_DYNAMIC_PAGE_OUTPUT;
  type Input = ReturnType<typeof example>;
  const input: Input & {focused?: {prefix: PlayerTarget[][]; pages: Input["pages"]}[]} =
    path ? await Bun.file(path).json() : example();
  const {basis,viewerSeatId,targets}=input;
  const offer=playerCastOfferSchema.parse(input.offer);
  const query=offer.targetQuery!;
  const pages=input.pages.map(p=>playerTargetPageSchema.parse({...p,basis,viewerSeatId,query}));
  const snapshot={basis,viewerSeatId,castOffers:[offer],visibleObjects:[]} as unknown as PlayerSnapshot;
  const focused = input.focused?.map(row => ({
    prefix: row.prefix,
    pages: row.pages.map(p => playerTargetPageSchema.parse({...p,basis,viewerSeatId,query})),
  }));
  return {snapshot,targets,pages,query,offer,focused};
}

test("every ordered dynamic pair reaches the cast command, including a changed pick", async () => {
  const {snapshot,targets,pages,query,offer,focused}=await fixture();
  if (focused) expect(focused).toHaveLength(targets.length+1);
  function forPrefix(groups: PlayerTarget[][]) {
    if (!focused) return pages;
    const key = (p:PlayerTarget[][]) => JSON.stringify(p.map(group=>group.map(playerTargetKey)));
    const row = focused.find(r => key(r.prefix) === key(groups));
    if (!row) throw Error("missing prefix");
    return row.pages;
  }
  expect(targets).toHaveLength(33);
  const load = async (groups: PlayerTarget[][], source: PlayerTargetPage[] = forPrefix(groups)) => {
    let view = snapshot;
    let index=0;
    await readContinuations(snapshot,{query, groups}, async request=>{
      expect(playerTargetPageRequestSchema.parse(request).prefix).toEqual(groups);
      expect(request.cursor).toEqual(index===0 ? null : source[index-1]!.cursor);
      return source[index++]!;
    }, plans=>{view=expandTargetPage(snapshot,query,plans);},new AbortController().signal);
    return mapCastOffers(view.castOffers!,true);
  };
  const root=await load([[]]);
  const start=beginCast(root,offer.source);
  if(start.kind!=="draft") throw Error("missing draft");
  const verify=async (a:PlayerTarget,source:PlayerTargetPage[])=>{
    const first=chooseCastTarget(root,start.draft,a);
    if(first.kind!=="draft") throw Error("missing first pick");
    const offers=await load([[a]],source);
    const undo=backCast(first.draft);
    expect(undo.kind).toBe("draft");
    expect(finishCastGroup(offers[0]!,first.draft).kind).toBe("ignored");
    for(const b of targets){
      const next=chooseCastTarget(offers,first.draft,b);
      if(playerTargetKey(a)===playerTargetKey(b)){expect(next.kind).toBe("ignored");continue;}
      if(next.kind!=="draft") throw Error("missing legal continuation");
      const end=finishCastGroup(offers[0]!,next.draft);
      if(end.kind!=="submit" || end.action.kind!=="cast-with-resources") throw Error("missing cast");
      expect(end.action.slotTargets).toEqual([[a,b]]);
    }
  };
  for(const a of targets) await verify(a,forPrefix([[a]]));
  const a=targets.at(-1)!,b=targets.at(-2)!;
  const missing=forPrefix([[a]]).map(p=>({...p, plans:p.plans.filter(row=>
    playerTargetKey(row[0]![0]!)!==playerTargetKey(a) || playerTargetKey(row[0]![1]!)!==playerTargetKey(b))}));
  await expect(verify(a,missing)).rejects.toThrow("missing legal continuation");
});

test("stale or cross-seat target pages never enter a draft", async () => {
  const {snapshot,pages,query}=await fixture();
  for(const wrong of [{query:query+1},{viewerSeatId:"other"},{basis:{...snapshot.basis,revision:"99"}}]){
    let published=false;
    await expect(readContinuations(snapshot,{query,groups:[[]]},async()=>({...pages[0]!,...wrong}),
      ()=>{published=true;},new AbortController().signal)).rejects.toThrow("Stale target page");
    expect(published).toBe(false);
  }
});

/** The focused route emits one completion per legal next click, including stopping. */
async function focusedOffers(candidates: PlayerTarget[], minimum: number, maximum: number, picked: PlayerTarget[]) {
  const { basis, viewerSeatId } = example();
  const offer = playerCastOfferSchema.parse({
    source: "source", targetQuery: 0, targetPlans: [[candidates.slice(0, minimum)]],
  });
  const snapshot = { basis, viewerSeatId, castOffers: [offer], visibleObjects: [] } as unknown as PlayerSnapshot;
  const groups = [picked];
  const remaining = candidates.filter(t => !picked.includes(t));
  const proofs = picked.length >= minimum ? [[picked]] : [];
  if (picked.length < maximum) {
    for (const target of remaining) {
      const size = target === candidates.at(-1) ? maximum : Math.max(picked.length + 1, minimum);
      proofs.push([[...picked, target, ...remaining.filter(t => t !== target)].slice(0, size)]);
    }
  }
  let view = snapshot;
  await readContinuations(snapshot, { query: 0, groups }, async request => {
    expect(request.prefix).toEqual(groups);
    const plans = request.cursor ? proofs.slice(2) : proofs.slice(0, 2);
    const cursor = !request.cursor && proofs.length > 2
      ? { picks: [picked.map(t => candidates.indexOf(t))], slot: 0, next: 2, triedEnd: false }
      : null;
    return playerTargetPageSchema.parse({ basis, viewerSeatId, query: 0, plans, cursor });
  }, plans => { view = expandTargetPage(snapshot, 0, plans); }, new AbortController().signal);
  return mapCastOffers(view.castOffers!, true);
}

test("a sampled three-pick quote cannot hide a different first click when four are legal", async () => {
  const targets = example().targets.slice(0, 4);
  const initial = mapCastOffers([playerCastOfferSchema.parse({
    source: "source", targetQuery: 0, targetPlans: [[targets.slice(0, 3)]],
  })], true);
  const start = beginCast(initial, "source");
  if (start.kind !== "draft") throw Error("missing draft");
  expect(castTargets(initial, start.draft)).toEqual([targets[0]!]);
  const confirmed = new Set<string>();
  const visit = async (draft: CastDraft, picked: PlayerTarget[]) => {
    const offers = await focusedOffers(targets, 3, 4, picked);
    const remaining = targets.filter(t => !picked.includes(t));
    expect(castTargets(offers, draft)).toEqual(remaining);
    const done = finishCastGroup(offers[0]!, draft);
    if (picked.length >= 3) {
      if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") throw Error("missing cast");
      expect(done.action.permanentTargets).toEqual(picked);
      confirmed.add(picked.map(playerTargetKey).join(","));
    } else expect(done.kind).toBe("ignored");
    for (const next of remaining) {
      const step = chooseCastTarget(offers, draft, next);
      if (step.kind !== "draft") throw Error("omitted ordered choice");
      const undo = backCast(step.draft);
      if (undo.kind !== "draft") throw Error("missing undo");
      expect(undo.draft.groups).toEqual([picked]);
      await visit(step.draft, [...picked, next]);
    }
  };
  await visit(start.draft, []);
  expect(confirmed.size).toBe(48);
});

test("a paged six-of-twelve set permits a changed fifth pick and a late first choice", async () => {
  const candidates = example().targets.slice(0, 12);
  const root = await focusedOffers(candidates, 6, 6, []);
  const start = beginCast(root, "source");
  if (start.kind !== "draft") throw Error("missing draft");
  let draft = start.draft;
  const picked: PlayerTarget[] = [];
  for (const position of [12, 2, 10, 4, 8, 0, 6, 8]) {
    const offers = await focusedOffers(candidates, 6, 6, picked);
    expect(finishCastGroup(offers[0]!, draft).kind).toBe("ignored");
    if (position === 0) {
      const undo = backCast(draft);
      if (undo.kind !== "draft") throw Error("missing undo");
      draft = undo.draft;
      picked.pop();
    } else {
      const target = candidates[position - 1]!;
      const step = chooseCastTarget(offers, draft, target);
      if (step.kind !== "draft") throw Error("missing fixed choice");
      draft = step.draft;
      picked.push(target);
      expect(chooseCastTarget(offers, draft, target).kind).toBe("ignored");
    }
  }
  const offers = await focusedOffers(candidates, 6, 6, picked);
  const done = finishCastGroup(offers[0]!, draft);
  if (done.kind !== "submit" || done.action.kind !== "cast-with-resources") throw Error("missing cast");
  expect(done.action.permanentTargets).toEqual(picked);
});

test("a legacy unpaged fixed set still submits its original verified ordering", () => {
  const targets = example().targets.slice(0, 6);
  const offers = mapCastOffers([playerCastOfferSchema.parse({ source: "source", targetPlans: [[targets]] })], true);
  let current = beginCast(offers, "source");
  for (const target of [...targets].reverse()) {
    if (current.kind !== "draft") throw Error("missing legacy choice");
    current = chooseCastTarget(offers, current.draft, target);
  }
  if (current.kind !== "submit" || current.action.kind !== "cast-with-resources") throw Error("missing legacy cast");
  expect(current.action.permanentTargets).toEqual(targets);
});
