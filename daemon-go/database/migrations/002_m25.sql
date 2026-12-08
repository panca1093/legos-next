-- Old issue IDs are opaque and remain stable in persisted links and cards.
INSERT INTO issues(id,parent,state,data)
SELECT id,parent,state,json_remove(json_set(data,'$.blocked_by',coalesce(json_extract(data,'$.needs'),json('[]'))),'$.needs')
FROM jobs;
DROP TABLE jobs;

UPDATE checks
SET data=json_remove(json_set(data,'$.spec.issue_id',json_extract(data,'$.spec.job_id')),'$.spec.job_id')
WHERE json_type(data,'$.spec.job_id') IS NOT NULL;

UPDATE permissions
SET data=json_remove(json_set(data,'$.issue_id',json_extract(data,'$.job_id')),'$.job_id')
WHERE json_type(data,'$.job_id') IS NOT NULL;

UPDATE events
SET data=json_remove(json_set(data,'$.issue_id',json_extract(data,'$.job_id')),'$.job_id')
WHERE json_type(data,'$.job_id') IS NOT NULL;

UPDATE events
SET type='issue.state_changed',
    data=json_set(data,'$.from',
        CASE json_extract(data,'$.from')
            WHEN 'pending' THEN 'todo' WHEN 'queued' THEN 'todo'
            WHEN 'starting' THEN 'in_progress' WHEN 'running' THEN 'in_progress'
            WHEN 'awaiting_permission' THEN 'in_progress' WHEN 'cancelling' THEN 'in_progress'
            WHEN 'failed' THEN 'blocked' ELSE json_extract(data,'$.from') END,
        '$.to',
        CASE json_extract(data,'$.to')
            WHEN 'pending' THEN 'todo' WHEN 'queued' THEN 'todo'
            WHEN 'starting' THEN 'in_progress' WHEN 'running' THEN 'in_progress'
            WHEN 'awaiting_permission' THEN 'in_progress' WHEN 'cancelling' THEN 'in_progress'
            WHEN 'failed' THEN 'blocked' ELSE json_extract(data,'$.to') END)
WHERE type='job.state_changed';

UPDATE issues
SET data=json_set(data,'$.run_id','run_'||lower(hex(randomblob(16))))
WHERE state IN ('queued','starting','running','awaiting_permission','cancelling');

INSERT INTO runs(id,parent,state,data)
SELECT json_extract(data,'$.run_id'),id,state,
    json_object('id',json_extract(data,'$.run_id'),'issue_id',id,'agent_id',json_extract(data,'$.agent_id'),'state',state)
FROM issues
WHERE json_type(data,'$.run_id')='text';
