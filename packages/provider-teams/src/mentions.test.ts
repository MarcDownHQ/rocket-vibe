import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { TeamsClient } from './client.ts';
import { TeamsMentionSearch, rosterPeople } from './mentions.ts';
import { TeamsDirectory } from './translate.ts';

const ME = '8:orgid:00000000-0000-0000-0000-000000000000';
const ADA = '8:orgid:11111111-1111-1111-1111-111111111111';
const BOB = '8:orgid:22222222-2222-2222-2222-222222222222';
const EVE = '8:orgid:33333333-3333-3333-3333-333333333333';
const RID = '19:fixture@thread.v2';

function fakeClient(calls: string[]) {
  return {
    roster: async (rid: string) => {
      calls.push(`roster ${rid}`);
      return { members: [{ id: ME }, { id: ADA }, { id: BOB }, { id: '28:bot' }] };
    },
    profiles: async (mris: string[]) => {
      calls.push(`profiles ${mris.length}`);
      return mris.flatMap((mri) => (mri === BOB ? [{ mri, displayName: 'Bob Lévesque' }] : []));
    },
    searchPeople: async (query: string) => {
      calls.push(`search ${query}`);
      return { Groups: [{ Suggestions: [{ MRI: EVE, DisplayName: 'Ève Example', UserPrincipalName: 'eve@example.org' }] }] };
    },
  } as unknown as TeamsClient;
}

test('the roster leaves me and bots out', () => {
  assert.deepEqual(rosterPeople({ members: [{ id: ME }, { id: ADA }, { id: '28:bot' }] }, ME), [ADA]);
  assert.deepEqual(rosterPeople(null, ME), []);
});

test('members first, named once by their profiles, accents folded, then the tenant search', async () => {
  const calls: string[] = [];
  const directory = new TeamsDirectory();
  directory.remember(ADA, 'Ada Lovelace');
  const search = new TeamsMentionSearch(fakeClient(calls), directory, ME);
  assert.deepEqual(await search.search(RID, 'leve'), [{ username: 'Bob Lévesque', uid: BOB }, { username: 'Ève Example', name: null, uid: EVE }]);
  assert.deepEqual(await search.search(RID, ''), [{ username: 'Ada Lovelace', uid: ADA }, { username: 'Bob Lévesque', uid: BOB }]);
  assert.deepEqual(calls, [`roster ${RID}`, 'profiles 1', 'search leve']);
  assert.equal(directory.name(EVE), 'Ève Example');
});
