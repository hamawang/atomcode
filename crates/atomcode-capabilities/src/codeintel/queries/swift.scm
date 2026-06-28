; Swift: functions, classes, structs, enums, protocols
;
; Node names per tree-sitter-swift grammar:
;   - function_declaration   (top-level and nested functions)
;   - class_declaration      (class definitions)
;   - struct_declaration     (struct definitions)
;   - enum_declaration       (enum definitions)
;   - protocol_declaration   (protocol definitions)

(function_declaration
  name: (identifier) @name) @definition

(class_declaration
  name: (type_identifier) @name) @definition

(struct_declaration
  name: (type_identifier) @name) @definition

(enum_declaration
  name: (type_identifier) @name) @definition

(protocol_declaration
  name: (type_identifier) @name) @definition
