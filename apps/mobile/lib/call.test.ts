import assert from 'node:assert/strict';
import {describe,test} from 'node:test';
import {RestClient} from './rest.ts';
import {memoizedCallAvailable,callContext,setProviderCalls,startConference,joinConference,probeCallAvailable,withoutToken,nativeJitsi,callGone,callOver,callRoom,callSends,signalledHere,type NativeCalls} from './call.ts';

test('existing Rocket.Chat call endpoints and media state remain unchanged',async()=>{
  const requests:{path:string;method:string;body:unknown}[]=[];
  const client=new RestClient('https://chat.example.test',{fetch:async(url,options)=>{
    const path=String(url).split('/api/v1/')[1];requests.push({path,method:options!.method!,body:options!.body?JSON.parse(String(options!.body)):null});
    return Response.json(path==='video-conference.start'?{data:{callId:'legacy-call'},success:true}:path==='video-conference.join'?{url:'https://jitsi.example.test/legacy',success:true}:{success:true});
  }});
  const detach=setProviderCalls(client,null);
  try{
    assert.equal(await probeCallAvailable(client),true);assert.equal(await probeCallAvailable(client),true);
    assert.equal(await startConference(client,'room'),'legacy-call');
    assert.equal(await joinConference(client,'legacy-call',{cam:false,mic:true}),'https://jitsi.example.test/legacy');
    assert.deepEqual(requests,[{path:'video-conference.capabilities',method:'GET',body:null},{path:'video-conference.start',method:'POST',body:{roomId:'room'}},{path:'video-conference.join',method:'POST',body:{callId:'legacy-call',state:{cam:false,mic:true}}}]);
  }finally{detach();}
});

test('Rocket.Chat availability belongs to an account client and uncertain failures can be retried',async()=>{
  let calls=0,status=503;
  const fetcher:typeof fetch=async()=>{calls++;return status===200?Response.json({success:true}):Response.json({success:false,error:'Unavailable'},{status});};
  const client=new RestClient('https://chat.example.test',{fetch:fetcher,sleep:async()=>{},random:()=>0});
  assert.equal(await probeCallAvailable(client),false);status=429;
  assert.equal(await probeCallAvailable(client),false);status=200;
  assert.equal(await probeCallAvailable(client),true);const previous=calls;
  assert.equal(await probeCallAvailable(client),true);assert.equal(calls,previous);
  const other=new RestClient(client.baseUrl,{fetch:async()=>Response.json({success:false,error:'no-videoconf-provider-app'},{status:400})});
  assert.equal(await probeCallAvailable(other),false);assert.equal(memoizedCallAvailable(client),true);assert.equal(memoizedCallAvailable(other),false);
});

test('native call callbacks are fenced by provider mount and visible view, including reused clients',async()=>{
  const client=new RestClient('https://native.example.test',{fetch:async()=>{throw new Error('Unexpected Rocket.Chat request');}});client.kind='vibez';
  let release:(value:string)=>void=()=>{},entered:()=>void=()=>{},alive:()=>boolean=()=>false;
  const started=new Promise<void>(resolve=>{entered=resolve;});
  const calls:NativeCalls={available:async()=>true,memo:()=>true,start:async(room,membership,current)=>{
    assert.equal(room,'room');assert.equal(membership,'grant');alive=current;entered();return new Promise<string>(resolve=>{release=resolve;});
  },join:async()=> 'https://meet.example.test/conference?jwt=a.b.c'};
  const detach=setProviderCalls(client,calls),before=callContext(client);
  assert.equal(await probeCallAvailable(client,'room','grant'),true);
  const pending=startConference(client,'room',{membership:'grant'});await started;assert(alive());
  const current=setProviderCalls(client,{...calls,start:async()=> 'fresh'});
  detach();assert.notEqual(callContext(client),before);assert.equal(alive(),false);release('old');
  await assert.rejects(pending,/call_scope_closed/);assert.equal(await startConference(client,'room'),'fresh');
  await assert.rejects(joinConference(client,'meeting',undefined,{alive:()=>false}),/call_scope_closed/);
  current();assert.equal(memoizedCallAvailable(client),false);assert.equal(await probeCallAvailable(client),false);
  await assert.rejects(startConference(client,'room'),/call_provider_unavailable/);
});

test('late availability response cannot seed a replacement provider cache',async()=>{
  let release:(response:Response)=>void=()=>{};
  const client=new RestClient('https://chat.example.test',{fetch:async()=>new Promise<Response>(resolve=>{release=resolve;})});
  const old=setProviderCalls(client,null),pending=probeCallAvailable(client);
  const current=setProviderCalls(client,null);old();release(Response.json({success:true}));
  assert.equal(await pending,false);assert.equal(memoizedCallAvailable(client),false);current();
});

describe('withoutToken', () => {
  test("the meeting's link never carries the joiner's token", () => {
    assert.equal(withoutToken('https://meet.example/RocketChat6ac0?jwt=abc.def#config.x=1'), 'https://meet.example/RocketChat6ac0');
    assert.equal(withoutToken('https://meet.example/room#x'), 'https://meet.example/room');
    assert.equal(withoutToken('https://meet.example/room'), 'https://meet.example/room');
  });
});

test('a Jitsi or kMeet meeting is joined natively with its token, nothing else is',()=>{
  assert.deepEqual(nativeJitsi('rocketchat','https://meet.barrut.me/RocketChatX#config.startWithAudioMuted=true'),{meeting:'https://meet.barrut.me/RocketChatX',token:null});
  assert.deepEqual(nativeJitsi('kchat','https://kmeet.infomaniak.com/abc-def?jwt=a.b%2Bc.d'),{meeting:'https://kmeet.infomaniak.com/abc-def',token:'a.b+c.d'});
  assert.equal(nativeJitsi('teams','https://teams.microsoft.com/l/call/0/0?users=a'),null);
  assert.equal(nativeJitsi('slack','https://app.slack.com/client/T/C?open=start_huddle'),null);
  assert.equal(nativeJitsi('rocketchat','http://meet.example/room'),null);
});

test("a call's chat is the room it was opened from, else a Mattermost plugin call's channel",()=>{
  assert.equal(callRoom('abc123','r1'),'r1');
  assert.equal(callRoom('mmcalls:ch1',undefined),'ch1');
  assert.equal(callRoom('mmcalls:ch1',''),'ch1');
  assert.equal(callRoom('mmcalls:',undefined),null);
  assert.equal(callRoom('abc123',undefined),null);
  assert.equal(callRoom('teams-ring:c', 'teams-ring:c'), null);
});

test('a native call shows a camera or screen button only where the engine says the call takes it',()=>{
  assert.deepEqual(callSends({canCamera:true,canScreen:true}),{camera:true,screen:true});
  assert.deepEqual(callSends({canCamera:false,canScreen:true}),{camera:false,screen:true});
  assert.deepEqual(callSends({}),{camera:false,screen:false});
  assert.deepEqual(callSends(null),{camera:false,screen:false});
});

test('a native call is over once the engine says so, even before anyone asked',async()=>{
  let told:(now:{state:string;reason?:string|null})=>void=()=>{},listening=0;
  const voice=(state:string,reason:string|null=null)=>({
    snapshot:()=>({state,reason}),
    addListener:(_event:'change',listener:typeof told)=>{told=listener;listening+=1;return{remove:()=>{listening-=1;}};},
  });
  assert.equal(await callOver(voice('disconnected','client_initiated')),'client_initiated');
  const running=callOver(voice('connecting'));
  told({state:'connected'});
  told({state:'disconnected',reason:'connection_failed'});
  assert.equal(await running,'connection_failed');
  assert.equal(listening,0);
});

test('a call holds the socket until the engine no longer has it',async()=>{
  let told:(now:{state:string;room?:string|null})=>void=()=>{};let listening=0;
  const voice=(state:string,room:string|null)=>({
    snapshot:()=>({state,room}),
    addListener:(_event:'change',listener:typeof told)=>{told=listener;listening+=1;return{remove:()=>{listening-=1;}};},
  });
  await callGone(voice('idle',null),'c-1');
  await callGone(voice('connected','another'),'c-1');
  let gone=false;
  const ended=callGone(voice('connecting','c-1'),'c-1').then(()=>{gone=true;});
  told({state:'connected',room:'c-1'});
  await Promise.resolve();
  assert.equal(gone,false);
  told({state:'disconnected',room:'c-1'});
  await ended;
  const replaced=callGone(voice('connected','c-1'),'c-1');
  told({state:'idle',room:null});
  await replaced;
  assert.equal(listening,0);
});

test('only an account that carries its calls itself keeps its socket for them',()=>{
  const client=new RestClient('https://chat.example.test',{});
  assert.equal(signalledHere(client),false);
  const holds=(calls:object)=>{const detach=setProviderCalls(client,calls as NativeCalls);const here=signalledHere(client);detach();return here;};
  assert.equal(holds({}),false);
  assert.equal(holds({placeExternal:async()=>{}}),true);
  assert.equal(holds({answerExternal:async()=>{}}),true);
  assert.equal(holds({carryPcm:async()=>{}}),true);
});

test('a Teams handoff ends the old provider session once when Android tears down to idle', async () => {
  type Snapshot = { state: string; room: string | null };
  const listeners = new Set<(now: Snapshot) => void>();
  const voice = {
    snapshot: () => ({ state: 'connected', room: 'first' }),
    addListener: (_: 'change', listener: (now: Snapshot) => void) => {
      listeners.add(listener);
      return { remove: () => listeners.delete(listener) };
    },
  };
  const left = callOver(voice, 'first');
  for (const tell of listeners) tell({ state: 'idle', room: null });
  assert.equal(listeners.size, 0);
  assert.equal(await left, 'client_initiated');
  assert.equal(await callOver(voice, 'stale'), 'client_initiated');
});
