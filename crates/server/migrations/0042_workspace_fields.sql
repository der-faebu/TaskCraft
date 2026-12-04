-- Custom fields of the whole workspace, shared by all its projects (project_id NULL), next to
-- the fields of a single project. A value stays keyed by the field's id in issues.custom, so an
-- issue keeps it when it moves to another project of the workspace.
ALTER TABLE custom_fields ADD COLUMN workspace_id uuid REFERENCES workspaces(id) ON DELETE CASCADE;
UPDATE custom_fields f SET workspace_id = p.workspace_id FROM projects p WHERE p.id = f.project_id;
ALTER TABLE custom_fields ALTER COLUMN workspace_id SET NOT NULL;
ALTER TABLE custom_fields ALTER COLUMN project_id DROP NOT NULL;
-- a project's field takes its project's workspace without every insert naming it
CREATE FUNCTION tc_custom_field_workspace() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.workspace_id IS NULL THEN
        NEW.workspace_id := (SELECT workspace_id FROM projects WHERE id = NEW.project_id);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER custom_fields_workspace BEFORE INSERT ON custom_fields FOR EACH ROW EXECUTE FUNCTION tc_custom_field_workspace();
CREATE UNIQUE INDEX custom_fields_workspace_name ON custom_fields (workspace_id, lower(name)) WHERE project_id IS NULL;

-- The fields every project has: its own and the workspace's (shared = true), with the project's id.
CREATE VIEW project_fields AS
    SELECT f.id, f.project_id, f.name, f.kind, f.options, f.description, f.position, false AS shared
      FROM custom_fields f WHERE f.project_id IS NOT NULL
    UNION ALL
    SELECT f.id, p.id, f.name, f.kind, f.options, f.description, f.position, true AS shared
      FROM custom_fields f JOIN projects p ON p.workspace_id = f.workspace_id WHERE f.project_id IS NULL;
