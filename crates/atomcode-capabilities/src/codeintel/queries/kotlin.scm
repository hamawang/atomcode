; Kotlin: functions, classes, objects
;
; Node names per tree-sitter-kotlin grammar:
;   - function_declaration   (top-level functions)
;   - class_declaration      (class definitions)
;   - object_declaration     (object declarations)

(function_declaration
  name: (simple_identifier) @name) @definition

(class_declaration
  name: (simple_identifier) @name) @definition

(object_declaration
  name: (simple_identifier) @name) @definition
