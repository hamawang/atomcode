; Zig: functions, structs, enums, unions
;
; Node names per tree-sitter-zig grammar:
;   - function_declaration       (fn definitions)
;   - variable_declaration       (const/var with struct/union/enum type)
;   - enum_declaration           (enum definitions)

(function_declaration
  name: (identifier) @name) @definition

(variable_declaration
  name: (identifier) @name
  type: (struct_declaration) @kind) @definition

(variable_declaration
  name: (identifier) @name
  type: (union_declaration) @kind) @definition

(variable_declaration
  name: (identifier) @name
  type: (enum_declaration) @kind) @definition
