import type { GoalAction } from '../work/GoalCard';
import type { Draft, DraftAction } from './HomeCards';
import { sessionTab } from '../app/WorkspaceSidebar';
import { ApiError, Client, errorText, type Page, type Schema } from '../../lib/client';
import { endpoint, mergeMessage, type Message, type Tab } from '../../lib/conversations';
import { unblock, upsert, type Goal } from '../../lib/goals';
import { useWorkspace } from '../app/useWorkspace';
import { useLiveData } from '../app/useLiveData';
import { type StudioTab } from '../app/tabs';
import type { RefObject } from 'react';

type Deps = Pick<ReturnType<typeof useLiveData>, 'goals' | 'setGoals' | 'setHandoffs' | 'home' | 'setHome' | 'setDrafts' | 'setShowWork' | 'setMessages' | 'refreshHome'> & {
  api: Client;
  conversation: Extract<Tab, { kind: 'agent' | 'session' }> | undefined;
  tabRef: RefObject<StudioTab | undefined>;
  forking: RefObject<boolean>;
  loadWorkspace: ReturnType<typeof useWorkspace>['loadWorkspace'];
  open: (next: StudioTab | null) => void;
  setError: (message: string) => void;
};

export function chatActions({ api, conversation, tabRef, forking, loadWorkspace, open, setError, goals, setGoals, setHandoffs, home, setHome, setDrafts, setShowWork, setMessages, refreshHome }: Deps) {
  async function send(
    text: string,
    key: string,
    files: NonNullable<Schema['ChatInput']['attachments']>,
    options?: {
      delivery?: Schema['ChatInput']['delivery'];
      quotes?: NonNullable<Schema['ChatInput']['quotes']>;
    },
  ) {
    if (!conversation) return false;
    setError('');
    const current = conversation.key;
    const body: Schema['ChatInput'] = {
      ...(text.trim() ? { text } : {}),
      ...(files.length ? { attachments: files } : {}),
      ...(options?.delivery ? { delivery: options.delivery } : {}),
      ...(options?.quotes?.length ? { quotes: options.quotes } : {}),
    };
    try {
      const { data } = await api.request<{ message: Message }>(endpoint(conversation), 'POST', body, { 'Idempotency-Key': key });
      if (tabRef.current?.key === current) {
        setMessages((items) => items.some((item) => item.id === data.message.id) ? items : mergeMessage(items, data.message));
      }
      if (home && conversation.kind === 'agent' && conversation.id === home.agent_id) {
        setShowWork(false);
        if (home.state === 'entries' && home.mode === 'none') setHome({ ...home, mode: 'task' });
        void refreshHome().catch(() => undefined);
      }
      return data.message.id;
    } catch (error) { setError(errorText(error)); return false; }
  }

  async function cancelQueued(messageId: string) {
    if (!conversation) return false;
    const current = conversation.key;
    const queuePath = conversation.kind === 'agent'
      ? `/agents/${conversation.id}/chat/queue/${messageId}`
      : `/sessions/${conversation.id}/queue/${messageId}`;
    try {
      const { data } = await api.request<Message>(queuePath, 'DELETE');
      if (tabRef.current?.key === current) {
        setMessages((items) => mergeMessage(items, data));
      }
      setError('');
      return true;
    } catch (error) { setError(errorText(error)); return false; }
  }

  async function forkSession(sessionId: string, messageId: string) {
    if (forking.current) return;
    forking.current = true;
    try {
      const { data } = await api.request<Schema['Session']>(`/sessions/${sessionId}/fork`, 'POST', { message_id: messageId });
      await loadWorkspace();
      open(sessionTab(data));
      setError('');
    } catch (error) { setError(errorText(error)); }
    finally { forking.current = false; }
  }

  async function askSideQuestion(input: Schema['SideQuestionInput']): Promise<{ answer: string }> {
    if (!conversation) {
      throw new Error('Side questions are only available in sessions and direct chats.');
    }
    const sidePath = conversation.kind === 'agent'
      ? `/agents/${conversation.id}/chat/side-question`
      : `/sessions/${conversation.id}/side-question`;
    const { data } = await api.request<Schema['SideQuestionResponse']>(sidePath, 'POST', input);
    return { answer: data.answer };
  }

  async function goalAction(id: string, action: GoalAction) {
    try {
      if (typeof action === 'object') {
        const [path, body] = unblock(id, action);
        await api.request(path, 'POST', body);
      }
      const { data } = typeof action === 'object' ? await api.request<Goal>(`/goals/${id}`) : await api.request<Goal>(`/goals/${id}/${action}`, 'POST', undefined,
        action === 'accept' || action === 'publish' ? { 'Idempotency-Key': crypto.randomUUID() } : undefined);
      setGoals((items) => upsert(items, data));
      setError('');
    } catch (error) { setError(errorText(error)); }
  }
  async function saveName(name: string) {
    const { data } = await api.request<Schema['Home']>('/home/name', 'PUT', { name });
    setHome(data);
  }

  async function chooseEntry(entry: 'plan' | 'task' | 'brainstorm') {
    const { data } = await api.request<Schema['Home']>('/home/entry', 'POST', { entry });
    setHome(data);
    setShowWork(false);
  }

  async function remoteCheck(path: string) {
    const { data } = await api.request<Schema['DoctorReport']>(`/node/doctor?repo_path=${encodeURIComponent(path)}`);
    const check = data.checks?.find((item) => item.id === 'remote:candidate');
    return check ? { ok: check.status === 'ok', message: check.message || '' } : undefined;
  }

  async function draftAction(draft: Draft, action: DraftAction, value?: string) {
    const path = `/drafts/${draft.id}/${action}`;
    try {
      const { data } = await api.request<Draft>(path, 'POST',
        action === 'accept' ? { revision: draft.revision, repo_path: value || undefined } : action === 'revise' ? { reason: value } : undefined);
      setDrafts((items) => items.some((item) => item.id === data.id) ? items.map((item) => item.id === data.id ? data : item) : [...items, data]);
      if (action === 'accept' || action === 'continue') {
        const board = await api.request<Page<Goal>>('/goals');
        setGoals(board.data.items || []);
        void loadWorkspace().catch((reason) => setError(errorText(reason)));
      }
      setShowWork(false);
    } catch (reason) {
      if (action === 'accept' && reason instanceof ApiError && reason.status === 409) {
        await refreshHome().catch(() => undefined);
        throw new Error('This proposal changed, so nothing was created. Review the current revision.');
      }
      throw reason;
    }
  }

  const selectChatAgent = async (agentId: string) => {
    if (!conversation) return;
    await api.request(`/sessions/${conversation.id}`, 'PATCH', { lead_agent_id: agentId });
    await loadWorkspace();
  };
  const acceptHandoff = async (id: string) => {
    const { data } = await api.request<Schema['Handoff']>(`/handoffs/${id}/accept`, 'POST');
    setHandoffs((items) => items.map((item) => item.id === data.id && item.state === 'pending' ? data : item));
  };
  const declineHandoff = async (id: string) => {
    const { data } = await api.request<Schema['Handoff']>(`/handoffs/${id}/decline`, 'POST');
    setHandoffs((items) => items.map((item) => item.id === data.id && item.state === 'pending' ? data : item));
  };
  return { send, cancelQueued, forkSession, askSideQuestion, goalAction, saveName, chooseEntry, remoteCheck, draftAction, selectChatAgent, acceptHandoff, declineHandoff };
}
